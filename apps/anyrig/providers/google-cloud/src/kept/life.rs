//! The rules by which Google deletes files of a bucket by their age. A rule there has no name, so anyrig knows its own
//! by its shape, and it leaves every other one as it is.

use anyrig_provider_contract::{AgeRule, Failure, Sooner};
use serde_json::{Value, json};

use crate::{
    call::{Again, Ask, Caller, refused::unreadable},
    kept::bucket::{Found, STORAGE, checked},
};

/// What an old version of a file is asked for. No bucket of anyrig's keeps any.
const ONLY_OLD_ONES: [&str; 3] = [
    "numNewerVersions",
    "daysSinceNoncurrentTime",
    "noncurrentTimeBefore",
];
/// A time that a program writes on a file by itself. No save has one.
const BY_OWN_TIME: [&str; 2] = ["daysSinceCustomTime", "customTimeBefore"];

fn rule(prefix: &str, days: &Value) -> Value {
    json!({
        "action": {"type": "Delete"},
        "condition": {"age": days, "matchesPrefix": [prefix]},
    })
}

/// Whether anyrig wrote this rule, for this prefix or for the whole bucket. A person has no reason to name an empty
/// prefix, because without one a rule is for the whole bucket too.
fn is_own(one: &Value, prefix: &str) -> bool {
    let days = &one["condition"]["age"];
    [prefix, ""].iter().any(|its| *one == rule(its, days))
}

fn rules(found: &Found) -> Vec<Value> {
    let all = found.lifecycle.as_ref();
    let all = all.and_then(|all| all["rule"].as_array());
    all.cloned().unwrap_or_default()
}

/// The rules to write. Nothing when they stand there already.
fn changed(rules: &[Value], prefix: &str, days: u32) -> Option<Vec<Value>> {
    let new = rule(prefix, &json!(days));
    let (own, mut others): (Vec<_>, Vec<_>) =
        rules.iter().cloned().partition(|one| is_own(one, prefix));
    if own == [new.clone()] {
        return None;
    }
    others.push(new);
    Some(others)
}

/// The rules of a person's that delete a save sooner. All parts of a condition have to hold together, so the age alone
/// says how soon it can be.
fn sooner(rules: &[Value], prefix: &str, days: u32) -> Vec<Sooner> {
    let mut found = Vec::new();
    for one in rules.iter().filter(|one| !is_own(one, prefix)) {
        let condition = &one["condition"];
        let mut never = ONLY_OLD_ONES.iter().chain(&BY_OWN_TIME);
        let takes_none =
            condition["isLive"] == json!(false) || never.any(|name| condition.get(*name).is_some());
        if one["action"]["type"] != "Delete" || takes_none {
            continue;
        }
        let its_days = condition["age"].as_u64();
        let its_days = its_days.map(|its| u32::try_from(its).unwrap_or(u32::MAX));
        let named = condition["matchesPrefix"].as_array();
        let named = named.map_or_else(
            || vec![""],
            |all| all.iter().filter_map(Value::as_str).collect(),
        );
        let mut all = named.into_iter();
        found.extend(all.find_map(|its| Sooner::than((prefix, days), None, its, its_days)));
    }
    found
}

impl Caller {
    /// Google changes nothing when somebody else changed the bucket in between.
    pub(super) async fn rule_by_age(
        &self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        let mut found = self.there(bucket).await?;
        if let Some(rules) = changed(&rules(&found), prefix, days) {
            let right = "storage.buckets.update";
            let was = found.metageneration.as_deref();
            let was =
                was.filter(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()));
            let was = was.ok_or_else(|| unreadable(right, "the bucket has no version"))?;
            let body = json!({"lifecycle": {"rule": rules}});
            let path = format!(
                "/storage/v1/b/{}?ifMetagenerationMatch={was}",
                checked(bucket)?
            );
            let ask = Ask::send("PATCH", STORAGE, path, right, &body, Again::WhenTooMany);
            self.json(&ask).await?;
            found = self.there(bucket).await?;
        }
        let rules = rules(&found);
        Ok(AgeRule {
            is_shown: changed(&rules, prefix, days).is_none(),
            sooner: sooner(&rules, prefix, days),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVES: &str = "anyrig/saves/";

    #[test]
    fn a_wider_rule_of_anyrig_s_goes_and_every_other_one_stays() {
        let theirs = json!({"action": {"type": "Delete"}, "condition": {"age": 3}});
        let before = [rule("", &json!(31)), theirs.clone(), rule(SAVES, &json!(9))];
        let after = changed(&before, SAVES, 31).expect("a change");
        assert_eq!(after, [theirs, rule(SAVES, &json!(31))]);
        assert_eq!(changed(&after, SAVES, 31), None);
        let days = Some(3);
        assert_eq!(sooner(&after, SAVES, 31), [Sooner { rule: None, days }]);
        assert_eq!(sooner(&after, SAVES, 3), []);
    }

    #[test]
    fn only_a_rule_that_can_take_a_save_is_named() {
        let deletes =
            |condition: Value| json!({"action": {"type": "Delete"}, "condition": condition});
        for other in [
            deletes(json!({"age": 3, "matchesPrefix": ["photos/"]})),
            deletes(json!({"age": 3, "isLive": false})),
            deletes(json!({"numNewerVersions": 2})),
            deletes(json!({"daysSinceCustomTime": 1})),
            json!({"action": {"type": "SetStorageClass", "storageClass": "ARCHIVE"}, "condition": {"age": 1}}),
        ] {
            assert_eq!(
                sooner(std::slice::from_ref(&other), SAVES, 31),
                [],
                "{other}"
            );
        }
        for (own, days) in [
            (json!({"createdBefore": "2027-01-01"}), None),
            (
                json!({"age": 3, "matchesPrefix": ["photos/", "anyrig/"]}),
                Some(3),
            ),
        ] {
            let found = sooner(&[deletes(own)], SAVES, 31);
            assert_eq!(found, [Sooner { rule: None, days }]);
        }
    }
}
