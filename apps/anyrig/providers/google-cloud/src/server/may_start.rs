//! What can be said before a start. Google cannot try one, so everything that it needs is asked for by itself,
//! and every reason against it comes in one answer.

use anyrig_provider_contract::{Failure, FailureKind, Order};
use serde_json::{Value, json};

use crate::{
    GoogleCloud, POLICY,
    call::{
        Again, Ask,
        refused::{Refused, nothing_started, unreadable},
    },
    server::start::zones,
    zones::room,
};

/// The services that a start needs, which a new project has switched off.
const SERVICES: [&str; 3] = [
    "compute.googleapis.com",
    "cloudbilling.googleapis.com",
    "cloudresourcemanager.googleapis.com",
];
/// Google takes at most this many rights in one question.
const AT_ONCE: usize = 100;

/// The rights in the role.
fn rights() -> Vec<String> {
    let role: Value = serde_json::from_str(POLICY).unwrap_or_default();
    let rights = role["includedPermissions"].as_array().cloned();
    let rights = rights.unwrap_or_default().into_iter();
    rights
        .filter_map(|right| right.as_str().map(str::to_owned))
        .collect()
}

/// Two rights that no start needs. Without them the list of everything that costs money fails as a whole, and a
/// login that is called ready has to be able to show its own servers.
const LISTS: [&str; 2] = ["compute.snapshots.list", "storage.buckets.list"];

/// Whether a login has to have it before a server starts. The other rights of the role are only for what is kept
/// and what is billed.
fn is_for_a_server(right: &str) -> bool {
    let others = [
        "storage.",
        "bigquery.",
        "artifactregistry.",
        "iam.",
        "compute.images.create",
        "compute.images.delete",
        "compute.images.setLabels",
        "compute.snapshots.",
        "compute.disks.createSnapshot",
        "compute.disks.useReadOnly",
        "compute.commitments.",
        "compute.reservations.",
    ];
    LISTS.contains(&right) || !others.iter().any(|other| right.starts_with(other))
}

impl GoogleCloud {
    /// Everything that was found missing. A question without an answer is a reason too, and never "all is well".
    pub(crate) async fn look_before(&self, order: &Order) -> Result<(), Vec<Failure>> {
        let mut missing = Vec::new();
        missing.extend(self.end_of(order).err());
        missing.extend(crate::price::types::checked(&order.server_type).err());
        if let Err(no) = self.caller.login.project().await {
            // Without a login every other question has the same answer.
            missing.push(no);
            return Err(missing);
        }
        let own = order.wishes.image.as_deref();
        let (services, rights, billing, way_in, fits) = tokio::join!(
            self.services(),
            self.rights(),
            self.pays(),
            self.caller.way_in(),
            self.fits(order, own),
        );
        match services {
            Ok(off) => missing.extend(off),
            Err(no) => missing.push(no.into()),
        }
        for asked in [rights, billing, way_in] {
            missing.extend(asked.err().map(Failure::from));
        }
        missing.extend(fits.err().into_iter().flatten());
        let mut each: Vec<Failure> = Vec::new();
        for failure in missing.into_iter().map(nothing_started) {
            if !each.contains(&failure) {
                each.push(failure);
            }
        }
        if each.is_empty() { Ok(()) } else { Err(each) }
    }

    /// The type, its price, its zones, the quotas and the image.
    async fn fits(&self, order: &Order, own: Option<&str>) -> Result<(), Vec<Failure>> {
        let one = |no: Refused| vec![no.failure];
        let prices = self.prices(&order.region).await.map_err(one)?;
        let kind = prices.kind(&order.server_type).map_err(|no| vec![no])?;
        let (place, whole, source) = tokio::try_join!(
            self.caller.place(&order.region),
            self.caller.whole_project(),
            self.source(kind, own),
        )
        .map_err(one)?;
        let Some(usual) = prices.usual_disk(kind) else {
            return Err(vec![prices.no_price(&kind.name)]);
        };
        let wished = order.wishes.disk_gib.map_or(0, u64::from);
        let disk = wished.max(usual).max(source.least_gib);
        let project = self.caller.login.project().await.map_err(|no| vec![no])?;
        let mut missing = room(project, &place, &whole, (kind, order.capacity), disk);
        missing.extend(self.is_agreed(order, &prices, (kind, usual, disk)).err());
        if zones(&place.zones(), kind).is_empty() {
            let why = format!("No zone of {} has the type {}", order.region, kind.name);
            missing.push(Failure::new(FailureKind::WrongRegion, why));
        }
        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing)
        }
    }

    /// Every service that is switched off, all in one refusal with one command.
    async fn services(&self) -> Result<Option<Failure>, Refused> {
        let project = self.caller.login.project().await?;
        let names = SERVICES.map(|name| format!("names=projects/{project}/services/{name}"));
        let path = format!(
            "/v1/projects/{project}/services:batchGet?{}",
            names.join("&")
        );
        let right = "serviceusage.services.get";
        let ask = Ask::get("serviceusage.googleapis.com", path, right);
        let said = self.caller.json(&ask).await?;
        let services = said["services"].as_array();
        let services = services.ok_or_else(|| unreadable(right, "it has no services"))?;
        let is_on = |name: &&str| {
            services.iter().any(|one| {
                let named = one["name"].as_str().unwrap_or_default();
                crate::call::words::last(named) == *name && one["state"].as_str() == Some("ENABLED")
            })
        };
        let off: Vec<&str> = SERVICES.into_iter().filter(|name| !is_on(name)).collect();
        if off.is_empty() {
            return Ok(None);
        }
        let why = format!(
            "These services are switched off in the project {project}: {}",
            off.join(", ")
        );
        Ok(Some(Failure::new(FailureKind::NotSetUp, why).with_fix(
            format!(
                "Switch them on: gcloud services enable {} --project={project}",
                off.join(" ")
            ),
        )))
    }

    /// Asks Google which of the rights this login has. Google leaves out what it does not have.
    async fn rights(&self) -> Result<(), Refused> {
        let project = self.caller.login.project().await?;
        let mut wanted = rights();
        wanted.retain(|right| is_for_a_server(right));
        let right = "resourcemanager.projects.get";
        let mut missing: Vec<&str> = Vec::new();
        for some in wanted.chunks(AT_ONCE) {
            let ask = Ask::send(
                "POST",
                "cloudresourcemanager.googleapis.com",
                format!("/v3/projects/{project}:testIamPermissions"),
                right,
                &json!({"permissions": some}),
                // It only asks, although it is a POST.
                Again::Reads,
            );
            let said = self.caller.json(&ask).await?;
            let has = said["permissions"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            let has = |right: &&String| has.iter().any(|one| one.as_str() == Some(right.as_str()));
            missing.extend(some.iter().filter(|right| !has(right)).map(String::as_str));
        }
        if missing.is_empty() {
            return Ok(());
        }
        let why = format!(
            "This login lacks rights in the project {project}: {}",
            missing.join(", ")
        );
        let who = self.caller.login.about().await?.account.as_deref();
        let who = who.unwrap_or("<account>");
        let role = "anyrig status --policy google-cloud > role.json";
        Err(Failure::new(FailureKind::NotAllowed, why)
            .with_fix(format!(
                "Make anyrig's role once and give it to this login: {role} && gcloud iam roles create anyrig \
                 --project={project} --file=role.json && gcloud projects add-iam-policy-binding {project} \
                 --member=user:{who} --role=projects/{project}/roles/anyrig"
            ))
            .into())
    }

    async fn pays(&self) -> Result<(), Refused> {
        let project = self.caller.login.project().await?;
        let right = "resourcemanager.projects.get";
        let path = format!("/v1/projects/{project}/billingInfo");
        let ask = Ask::get("cloudbilling.googleapis.com", path, right);
        let said: Value = self.caller.json(&ask).await?;
        // Google leaves a field out when it is false.
        if said["billingEnabled"].as_bool() == Some(true) {
            return Ok(());
        }
        let why = format!("The project {project} has no account that pays for it");
        Err(Failure::new(FailureKind::NotSetUp, why)
            .with_fix(format!(
                "Give it one: https://console.cloud.google.com/billing/linkedaccount?project={project}"
            ))
            .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_role_can_be_read_and_names_what_an_end_and_the_whole_list_need() {
        let mut rights = rights();
        for needed in [
            "compute.instances.create",
            "compute.instances.delete",
            "compute.disks.delete",
            "compute.zoneOperations.get",
            "compute.snapshots.list",
            "storage.buckets.list",
        ] {
            assert!(rights.iter().any(|right| right == needed), "{needed}");
            assert!(is_for_a_server(needed), "{needed}");
        }
        let all = rights.len();
        rights.sort_unstable();
        rights.dedup();
        assert_eq!(rights.len(), all, "a right stands there twice");
    }
}
