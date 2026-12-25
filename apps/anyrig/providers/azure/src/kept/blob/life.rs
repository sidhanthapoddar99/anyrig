//! The rules by which Azure deletes files by their age. It keeps one policy for a whole storage account, and a change
//! replaces it. So every rule that somebody else made is sent back as it was.

use anyrig_provider_contract::{AgeRule, Failure, Sooner};
use serde_json::{Value, json};

use super::{Place, sign::short_name};
use crate::{
    call::Caller,
    refused::{Refused, unreadable},
    value::{at, needed, text},
};

const API: &str = "api-version=2023-05-01";
const WHAT: &str = "let old files be deleted";
/// The ages that Azure can go by.
const AGES: [&str; 3] = [
    "daysAfterModificationGreaterThan",
    "daysAfterCreationGreaterThan",
    "daysAfterLastAccessTimeGreaterThan",
];

/// One rule of anyrig's, for what lies below a prefix of one bucket.
struct Own {
    name: String,
    below: String,
    days: u32,
}

impl Own {
    fn new(place: &Place, prefix: &str, days: u32) -> Self {
        let below = format!("{}/{prefix}", place.container);
        Self {
            name: format!("anyrig{}", short_name(&below)),
            below,
            days,
        }
    }

    fn rule(&self) -> Value {
        json!({
            "enabled": true,
            "name": self.name,
            "type": "Lifecycle",
            "definition": {
                "filters": { "blobTypes": ["blockBlob"], "prefixMatch": [self.below] },
                "actions": { "baseBlob": { "delete": { AGES[0]: self.days } } },
            },
        })
    }

    /// Whether this rule does what anyrig asks for, and no more. Azure gives a number back as `31.0`.
    fn is(&self, rule: &Value) -> bool {
        let actions = at(rule, "definition/actions").and_then(Value::as_object);
        let only = |its: &Value, name: &str| {
            its.as_object().is_some_and(|all| {
                all.iter()
                    .all(|(key, value)| key == name || value.is_null())
            })
        };
        text(rule, "name") == Some(&self.name)
            && is_on(rule)
            && prefixes(rule) == [self.below.as_str()]
            && actions.is_some_and(|all| only(&json!(all), "baseBlob"))
            && at(rule, "definition/actions/baseBlob").is_some_and(|its| only(its, "delete"))
            && age(rule) == Some(self.days)
    }
}

fn is_on(rule: &Value) -> bool {
    rule["enabled"] != json!(false)
}

fn prefixes(rule: &Value) -> Vec<&str> {
    let all = at(rule, "definition/filters/prefixMatch").and_then(Value::as_array);
    all.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// After how many days a rule deletes at the soonest. Nothing when it deletes no file by its age.
fn age(rule: &Value) -> Option<u32> {
    let delete = at(rule, "definition/actions/baseBlob/delete")?;
    let days = AGES.iter().filter_map(|age| delete[*age].as_f64());
    let days = days.min_by(f64::total_cmp)?;
    // Azure takes no more than 99999 days.
    let whole = days.clamp(0.0, f64::from(u32::MAX)).floor();
    format!("{whole:.0}").parse().ok()
}

/// The rules of a person's that delete below this place sooner. A rule without a prefix is for the whole account.
fn sooner(rules: &[Value], own: &Own) -> Vec<Sooner> {
    let mut found = Vec::new();
    for rule in rules.iter().filter(|rule| is_on(rule)) {
        let filters = &rule["definition"]["filters"];
        let kinds = filters["blobTypes"].as_array();
        let takes_files = kinds.is_none_or(|all| all.contains(&json!("blockBlob")));
        // No save has a tag of the index.
        let has_tag = filters["blobIndexMatch"]
            .as_array()
            .is_some_and(|all| !all.is_empty());
        let name = text(rule, "name");
        let days = age(rule);
        if name == Some(&own.name) || !takes_files || has_tag || days.is_none() {
            continue;
        }
        let mut named = prefixes(rule);
        if named.is_empty() {
            named.push("");
        }
        let than = (own.below.as_str(), own.days);
        let mut named = named.into_iter();
        found.extend(named.find_map(|its| Sooner::than(than, name, its, days)));
    }
    found
}

fn rules(policy: &Value) -> Result<Vec<Value>, Refused> {
    match at(policy, "properties/policy/rules") {
        Some(Value::Array(rules)) => Ok(rules.clone()),
        None => Ok(Vec::new()),
        Some(_) => Err(unreadable(WHAT, "its rules are no list")),
    }
}

impl Caller {
    async fn policy(&self, path: &str) -> Result<Vec<Value>, Refused> {
        match self.get(path, WHAT).await {
            Ok(said) => rules(&said.body),
            Err(no) if no.is_missing(&["ManagementPolicyNotFound", "ResourceNotFound"]) => {
                Ok(Vec::new())
            }
            Err(other) => Err(other),
        }
    }

    pub(super) async fn rule_by_age(
        &self,
        place: &Place,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        let account = self.storage_account(&place.account).await?;
        let id = needed(&account, "id", WHAT)?;
        let path = format!("{id}/managementPolicies/default?{API}");
        let own = Own::new(place, prefix, days);
        // An older one of anyrig's took the whole bucket.
        let wide = Own::new(place, "", days).name;
        let is_wide = |rule: &Value| wide != own.name && text(rule, "name") == Some(&wide);
        let is_right =
            |rules: &[Value]| rules.iter().any(|rule| own.is(rule)) && !rules.iter().any(is_wide);
        let mut rules = self.policy(&path).await?;
        if !is_right(&rules) {
            rules.retain(|rule| text(rule, "name") != Some(&own.name) && !is_wide(rule));
            rules.push(own.rule());
            let body = json!({ "properties": { "policy": { "rules": rules } } });
            self.change("PUT", &path, Some(&body), WHAT).await?;
            rules = self.policy(&path).await?;
        }
        Ok(AgeRule {
            is_shown: is_right(&rules),
            sooner: sooner(&rules, &own),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(days: u32) -> Own {
        let place = Place::read("mine123/anyrig-runs").expect("a bucket");
        Own::new(&place, "anyrig/saves/", days)
    }

    fn theirs(filters: Value, delete: Value) -> Value {
        json!({ "name": "theirs", "definition": {
            "filters": filters,
            "actions": { "baseBlob": { "delete": delete } },
        } })
    }

    #[test]
    fn a_rule_is_known_again_as_azure_gives_it_back() {
        let own = own(31);
        let mut rule = own.rule();
        assert!(own.is(&rule));
        rule["definition"]["actions"]["baseBlob"]["delete"][AGES[0]] = json!(31.0);
        rule["definition"]["actions"]["snapshot"] = Value::Null;
        assert!(own.is(&rule));
        let mut other = rule.clone();
        other["definition"]["filters"]["prefixMatch"] = json!(["anyrig-runs/"]);
        assert!(!own.is(&other));
        rule["definition"]["actions"]["baseBlob"]["tierToCool"] = json!({ AGES[0]: 1 });
        assert!(!own.is(&rule));
    }

    #[test]
    fn only_a_rule_that_can_take_a_save_is_named() {
        let files =
            |prefixes: Value| json!({ "blobTypes": ["blockBlob"], "prefixMatch": prefixes });
        let after = |days: u32| json!({ AGES[1]: days });
        let named = |rule| !sooner(&[rule], &own(31)).is_empty();
        assert!(named(theirs(
            json!({ "blobTypes": ["blockBlob"] }),
            after(3)
        )));
        assert!(named(theirs(
            files(json!(["x/", "anyrig-runs/"])),
            after(3)
        )));
        assert!(!named(theirs(
            files(json!(["anyrig-runs/photos/"])),
            after(3)
        )));
        assert!(!named(theirs(files(json!(["anyrig-runs/"])), after(31))));
        assert!(!named(theirs(
            json!({ "blobTypes": ["appendBlob"] }),
            after(3)
        )));
        assert!(!named(own(3).rule()), "its own is replaced, and not named");
        let mut off = theirs(json!({}), after(3));
        off["enabled"] = json!(false);
        assert!(!named(off));
    }
}
