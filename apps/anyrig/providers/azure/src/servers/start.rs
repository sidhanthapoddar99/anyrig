//! Starting a server: a group of its own, and in it one deployment that holds everything, its end included.
//!
//! Azure finishes a deployment without this computer. So a program that dies after the one request leaves a
//! server that ends by itself, and nothing exists at Azure before every check has passed.

use anyrig_base::{
    budget::{self, Purpose},
    steps,
};
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::{id::RecordId, server::Capacity};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::SignedDuration;
use serde_json::{Value, json};

use super::plan::{Plan, can_be_asked, unsupported};
use crate::{
    call::Caller,
    group::{DEPLOY_API, GROUPS_API, Id, Own, STATE, tags},
    refused::Refused,
    schedule::{LEFT, minute, time_of_day},
    server::Deployed,
};

/// The whole of a server as a template of Azure's. Only its parameters differ from start to start.
const TEMPLATE: &str = include_str!("template.json");
/// How often the deployment is looked at, and for how long at most.
const PAUSE: SignedDuration = SignedDuration::from_secs(5);
const LONGEST: SignedDuration = SignedDuration::from_mins(10);
/// After a lost answer, so many looks in a row have to find no deployment before it counts as never sent.
const UNSEEN: u32 = 4;

impl Caller {
    pub(crate) async fn start_server(&self, order: &Order) -> Result<Machine, Failure> {
        can_be_asked(order, self.clock.now())?;
        let ((), (), plan) =
            tokio::try_join!(self.is_enabled(), self.has_services(), self.plan(order))?;
        if self.group(&order.tag).await?.is_some() {
            // It has this very record in its name, so a server of it may run in there.
            let why = format!("Azure has a group for server {} already", order.tag);
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        // A tag that says "pending" for ever would be wrong, so only the group carries that one.
        let all_tags = tags(
            &order.tag,
            &order.name,
            order.project.as_deref(),
            Some(minute(order.end)),
        );
        let path = format!("{}?{GROUPS_API}", self.group_path(&order.tag));
        let body = json!({ "location": order.region, "tags": all_tags });
        let made = self
            .change("PUT", &path, Some(&body), "make the server's group")
            .await;
        steps::reached("azure.group");
        match made {
            Ok(_) => {}
            Err(no) if no.failure.may_have_happened() => {
                return Err(self.undo(&order.tag, no.into()).await);
            }
            Err(no) => return Err(no.into()),
        }
        match self.deploy(order, &plan, all_tags).await {
            Ok(machine) => Ok(machine),
            Err(why) => {
                let why = self.marked_if_it_ran(&order.tag, why).await;
                Err(self.undo(&order.tag, why).await)
            }
        }
    }

    async fn deploy(&self, order: &Order, plan: &Plan, tags: Value) -> Result<Machine, Failure> {
        let path = format!("{}?{DEPLOY_API}", self.deployment_path(&order.tag));
        let body = deployment(order, plan, tags)?;
        let what = "start the server";
        let sent = self.start(&path, &body, what).await;
        steps::reached("azure.deployment");
        let lost = match sent {
            Ok(_) => None,
            // Its answer was lost once, and it is at work since.
            Err(no) if no.has(&["DeploymentActive"]) => None,
            Err(no) if no.failure.may_have_happened() => Some(no.failure),
            Err(no) => return Err(no.into()),
        };
        // It costs money from here on, so nothing about it waits for a turn.
        budget::with(Purpose::End, async {
            self.deployed_in_time(&order.tag, lost).await?;
            steps::reached("azure.made");
            self.made(order).await
        })
        .await
    }

    /// Waits until Azure says that the deployment is done. `lost` is why nobody knows whether it was sent.
    async fn deployed_in_time(&self, tag: &RecordId, lost: Option<Failure>) -> Result<(), Failure> {
        let begun = self.clock.now();
        let mut unseen = 0;
        while self.clock.now().duration_since(begun) < LONGEST {
            match self.deployed(tag).await {
                Ok(Deployed::Over { is_good: true, .. }) => return Ok(()),
                Ok(Deployed::Over { error, .. }) => {
                    return Err(Refused::later("start the server", &error).into());
                }
                Ok(Deployed::AtWork) => unseen = 0,
                Ok(Deployed::No) => unseen += 1,
                Err(no) if says_nothing(&no.failure) => {}
                Err(no) => return Err(no.into()),
            }
            if unseen >= UNSEEN {
                let why = "Azure shows no deployment, although it was asked for one";
                return Err(lost.unwrap_or_else(|| Failure::new(FailureKind::NoAnswer, why)));
            }
            self.clock.sleep(PAUSE).await;
        }
        let why = "Azure did not finish the server within ten minutes";
        Err(Failure::new(FailureKind::NoAnswer, why))
    }

    /// The server that was made, once Azure shows that it holds the end that was asked for.
    async fn made(&self, order: &Order) -> Result<Machine, Failure> {
        let unproved = |why: String| Failure::new(FailureKind::NoAnswer, why);
        let Some(server) = self.server(&order.tag).await? else {
            return Err(unproved(
                "Azure made the server and does not show it".to_owned(),
            ));
        };
        let id = Id {
            tag: order.tag.clone(),
            vm: Some(server.vm.clone()),
        };
        let end = self.prove_end(&id).await?;
        if end != Some(minute(order.end)) {
            let end = end.map_or_else(|| "none".to_owned(), |end| end.to_string());
            return Err(unproved(format!(
                "The server does not hold the end that it was asked for: {end}"
            )));
        }
        if minute(order.end).duration_since(self.clock.now()) < LEFT {
            let why = "Azure took so long to make the server that its end would come a day late";
            return Err(unproved(why.to_owned()));
        }
        let parts = self.parts(&order.tag).await?;
        if parts.len() != 2 {
            return Err(unproved(format!(
                "Azure does not show the server's disk and its address, only {parts:?}"
            )));
        }
        self.tag_disk(order).await;
        Ok(Machine {
            id: Id::text(&order.tag, Some(&server.vm)),
            tag: Some(order.tag.clone()),
            pending: true,
            parts,
            started_at: Some(server.made_at),
            price_per_hour: None,
        })
    }

    /// Azure makes the disk together with the machine and gives it no tag, and the bill is told apart by tags.
    /// Without it only a line of the bill has no name, so this never fails a start.
    async fn tag_disk(&self, order: &Order) {
        let tags = tags_of_things(tags(
            &order.tag,
            &order.name,
            order.project.as_deref(),
            Some(minute(order.end)),
        ));
        let path = format!(
            "{}?{}",
            self.own_path(&order.tag, Own::Disk),
            Own::Disk.api()
        );
        let _ = self
            .change(
                "PATCH",
                &path,
                Some(&json!({ "tags": tags })),
                "tag the disk",
            )
            .await;
    }
}

/// A look that brought no answer. Azure is at work on the server all the same, so it is no reason to end it.
fn says_nothing(failure: &Failure) -> bool {
    matches!(
        failure.kind,
        FailureKind::NoAnswer | FailureKind::RateLimited | FailureKind::Unreachable
    )
}

/// The tags without the one that says how far the start is, because nobody would change it later.
fn tags_of_things(mut tags: Value) -> Value {
    if let Some(tags) = tags.as_object_mut() {
        tags.remove(STATE);
    }
    tags
}

/// The body of the one request that makes everything.
fn deployment(order: &Order, plan: &Plan, tags: Value) -> Result<Value, Failure> {
    let template: Value = serde_json::from_str(TEMPLATE).map_err(|why| {
        let why = format!("anyrig's own template for Azure cannot be read: {why}");
        unsupported(why, "Report it")
    })?;
    let value = |value: Value| json!({ "value": value });
    Ok(json!({ "properties": {
        // Never `Complete`, which deletes what the template does not name.
        "mode": "Incremental",
        "template": template,
        "parameters": {
            "tags": value(tags_of_things(tags)),
            "size": value(json!(order.server_type)),
            "image": value(plan.image.clone()),
            "diskGib": value(json!(plan.disk_gib)),
            "spot": value(json!(order.capacity == Capacity::Spot)),
            "login": value(json!(order.keys.login.trim())),
            // The server's first host key stands in it. The template takes it as a secret, so that nobody can
            // read it back from the deployment.
            "boot": value(json!(STANDARD.encode(&order.boot))),
            "end": value(json!(time_of_day(order.end))),
        },
    } }))
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::{Keys, Wishes};

    use super::*;
    use crate::price::DISK;

    fn order(capacity: Capacity) -> Order {
        Order {
            tag: "rec_00000000000000000000000000".parse().expect("an ID"),
            name: "test".to_owned(),
            project: None,
            server_type: "Standard_D2s_v5".to_owned(),
            region: "eastus".to_owned(),
            capacity,
            end: "2026-01-01T14:07:40Z".parse().expect("a time"),
            keys: Keys {
                login: "ssh-ed25519 AAAA anyrig\n".to_owned(),
                host: "secret".to_owned(),
            },
            boot: "#cloud-config\n{\"secret\":1}\n".to_owned(),
            wishes: Wishes::default(),
        }
    }

    #[test]
    fn the_template_makes_six_things_and_its_end_is_one_of_them() {
        let template: Value = serde_json::from_str(TEMPLATE).expect("JSON");
        let all = template["resources"].as_array().expect("a list");
        let names: Vec<_> = all.iter().filter_map(|one| one["name"].as_str()).collect();
        let own = Own::ALL.iter().filter(|own| **own != Own::Disk);
        for own in own {
            let one = all.iter().find(|one| one["name"] == own.name());
            let one = one.unwrap_or_else(|| panic!("there is no {}", own.name()));
            assert_eq!(one["type"], own.kind());
        }
        assert_eq!(names.len(), 6, "{names:?}");
        assert_eq!(template["parameters"]["boot"]["type"], "secureString");
        assert!(template.get("outputs").is_none());
    }

    #[test]
    fn only_the_secret_parameter_holds_the_boot_text() {
        let plan = Plan {
            image: json!({}),
            disk_gib: DISK,
        };
        let mut body =
            deployment(&order(Capacity::Spot), &plan, json!({ STATE: "pending" })).expect("a body");
        let parameters = &mut body["properties"]["parameters"];
        assert_eq!(parameters["end"]["value"], "1407");
        assert_eq!(parameters["spot"]["value"], true);
        assert_eq!(parameters["tags"]["value"], json!({}));
        parameters["boot"].take();
        assert!(!body.to_string().contains("secret\\"));
        assert_eq!(body["properties"]["mode"], "Incremental");
    }

    #[test]
    fn an_end_that_azure_cannot_hold_is_refused_before_anything_is_asked() {
        let order = order(Capacity::OnDemand);
        let at = |text: &str| text.parse().expect("a time");
        assert!(can_be_asked(&order, at("2026-01-01T10:00:00Z")).is_ok());
        assert!(can_be_asked(&order, at("2026-01-01T13:40:00Z")).is_err());
        assert!(can_be_asked(&order, at("2025-12-31T14:07:00Z")).is_err());
    }
}
