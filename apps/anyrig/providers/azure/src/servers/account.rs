//! Whether the subscription can be used at all: its state, its services and the rights of the login.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde_json::Value;

use crate::{
    ROLE,
    call::Caller,
    refused::Refused,
    value::{needed, text},
};

/// Every service that a start needs. Without the last one the server would have no end.
const SERVICES: [&str; 4] = [
    "Microsoft.Resources",
    "Microsoft.Compute",
    "Microsoft.Network",
    "Microsoft.DevTestLab",
];
/// How long a yes about the services holds, so that several starts do not ask again.
const HOLDS: SignedDuration = SignedDuration::from_hours(1);

impl Caller {
    /// The subscription's ID as Azure says it, once it is certain that it can be used.
    pub(crate) async fn account(&self) -> Result<String, Refused> {
        let what = "show the subscription";
        let path = format!("{}?api-version=2021-01-01", self.subscription());
        let said = self.get(&path, what).await?.body;
        let id = needed(&said, "subscriptionId", what)?.to_ascii_lowercase();
        if id != self.login.subscription {
            let why =
                format!("Azure was asked about another subscription than it answered for: {id}");
            return Err(Refused::none(FailureKind::NoAnswer, why));
        }
        Ok(id)
    }

    /// Whether something can be started in it. One that is turned off still answers and can still end servers.
    pub(crate) async fn is_enabled(&self) -> Result<(), Failure> {
        let what = "show the subscription";
        let path = format!("{}?api-version=2021-01-01", self.subscription());
        let said = self.get(&path, what).await?.body;
        let state = needed(&said, "state", what)?;
        if state == "Enabled" {
            return Ok(());
        }
        let name = text(&said, "displayName").unwrap_or(&self.login.subscription);
        let limit = match text(&said, "subscriptionPolicies/spendingLimit") {
            Some("On") => {
                ". It has a spending limit, and Azure turns it off when its credit is used up"
            }
            _ => "",
        };
        let why =
            format!("The subscription {name} is {state} at Azure, so nothing starts in it{limit}");
        Err(Failure::new(FailureKind::NotSetUp, why)
            .with_fix("Turn it on again in the Azure portal, under Subscriptions"))
    }

    /// Refuses when one of the services is off, and names all of them that are.
    pub(crate) async fn has_services(&self) -> Result<(), Failure> {
        let now = self.clock.now();
        let known = |at: &jiff::Timestamp| *at <= now && now.duration_since(*at) < HOLDS;
        if self.services_at().as_ref().is_some_and(known) {
            return Ok(());
        }
        let (a, b, c, d) = tokio::try_join!(
            self.is_service_on(SERVICES[0]),
            self.is_service_on(SERVICES[1]),
            self.is_service_on(SERVICES[2]),
            self.is_service_on(SERVICES[3]),
        )?;
        let off: Vec<_> = SERVICES
            .into_iter()
            .zip([a, b, c, d])
            .filter(|(_, is_on)| !is_on)
            .map(|(name, _)| name)
            .collect();
        if off.is_empty() {
            *self.services_at() = Some(now);
            return Ok(());
        }
        let why = format!(
            "These services of the subscription are off: {}",
            off.join(", ")
        );
        let commands: Vec<_> = off
            .iter()
            .map(|name| {
                let id = &self.login.subscription;
                format!("az provider register --namespace {name} --subscription {id}")
            })
            .collect();
        let fix = format!(
            "Switch them on, which takes a few minutes: {}",
            commands.join(" && ")
        );
        Err(Failure::new(FailureKind::NotSetUp, why).with_fix(fix))
    }

    fn services_at(&self) -> std::sync::MutexGuard<'_, Option<jiff::Timestamp>> {
        // What it guards is one moment, which no panic can leave half written.
        let held = self.services_at.lock();
        held.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Every word but `Registered` counts as off.
    async fn is_service_on(&self, name: &str) -> Result<bool, Refused> {
        let what = "show a service of the subscription";
        let path = format!(
            "{}/providers/{name}?api-version=2021-04-01",
            self.subscription()
        );
        let said = self.get(&path, what).await?.body;
        Ok(needed(&said, "registrationState", what)? == "Registered")
    }

    /// Refuses when the login lacks a right that a start needs, and names each. Azure documents the question
    /// for a group and not for a whole subscription. So when it brings no answer, nothing is concluded from
    /// that, and a right that is missing shows when the server is asked for.
    pub(crate) async fn has_rights(&self) -> Result<(), Failure> {
        let path = format!(
            "{}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01",
            self.subscription()
        );
        let Ok(roles) = self.all(&path, "show the rights of the login").await else {
            return Ok(());
        };
        let missing: Vec<_> = needed_rights()
            .into_iter()
            .filter(|action| !roles.iter().any(|role| allows(role, action)))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let why = format!("The login may not do this at Azure: {}", missing.join(", "));
        Err(Failure::new(FailureKind::NotAllowed, why)
            .with_fix("Give it the role that this prints: anyrig status --policy azure"))
    }
}

/// The actions of the role that anyrig ships. The file is a part of the program, so it can always be read.
fn needed_rights() -> Vec<String> {
    let role: Value = serde_json::from_str(ROLE).unwrap_or_default();
    let actions = role.get("Actions").and_then(Value::as_array);
    let actions = actions.into_iter().flatten().filter_map(Value::as_str);
    actions.map(str::to_owned).collect()
}

/// Whether one role allows this action. What a role takes back counts only within that role.
fn allows(role: &Value, action: &str) -> bool {
    let any = |name: &str| {
        let all = role.get(name).and_then(Value::as_array);
        let mut all = all.into_iter().flatten().filter_map(Value::as_str);
        all.any(|pattern| fits(&pattern.to_ascii_lowercase(), &action.to_ascii_lowercase()))
    };
    any("actions") && !any("notActions")
}

/// Whether a pattern with any number of `*` covers this text.
fn fits(pattern: &str, text: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(text) = text.strip_prefix(first) else {
        return false;
    };
    (0..=text.len()).any(|at| text.is_char_boundary(at) && fits(rest, &text[at..]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_right_is_there_only_when_a_role_says_so() {
        let owner = json!({ "actions": ["*"], "notActions": [] });
        let reader = json!({ "actions": ["*/read"], "notActions": [] });
        let held = json!({ "actions": ["Microsoft.Compute/*"], "notActions": ["*/delete"] });
        assert!(allows(&owner, "Microsoft.DevTestLab/schedules/write"));
        assert!(allows(&reader, "microsoft.compute/disks/read"));
        assert!(!allows(&reader, "Microsoft.Compute/disks/write"));
        assert!(allows(&held, "Microsoft.Compute/disks/write"));
        assert!(!allows(&held, "Microsoft.Compute/disks/delete"));
    }

    #[test]
    fn the_role_asks_for_no_right_to_give_rights() {
        let rights = needed_rights();
        assert!(
            rights
                .iter()
                .any(|right| right == "Microsoft.DevTestLab/schedules/write")
        );
        for right in rights {
            assert!(!right.contains('*'), "{right}");
            assert!(!right.contains("roleAssignments"), "{right}");
        }
    }
}
