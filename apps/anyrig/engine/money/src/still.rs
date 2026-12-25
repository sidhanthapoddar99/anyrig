//! What costs money although no server runs: buckets, snapshots, images, kept disks and addresses. It is only
//! for looking. Nothing here is offered for deletion, because a tag proves nothing.

use anyrig_caps::{Running, sum};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, words::bytes};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

/// Everything beside the servers that this computer keeps, and that stands on the accounts that were asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct StillBilling {
    /// Each one once. The most expensive first, and then those whose price nobody knows.
    pub things: Vec<Thing>,
    /// What those with a known price cost together.
    pub per_hour: Usd,
    /// The same for a month. What bills by the hour counts with the 31 days of the longest one.
    pub per_month: Usd,
    /// How many have no known price. They are never counted as free.
    pub not_priced: usize,
    /// The accounts and regions that answered. Nobody looked into any other one, so what stands there is not here.
    pub looked_in: Vec<String>,
    /// The accounts and regions that gave no answer, or have none to give. More may stand there.
    pub not_seen: Vec<NotSeen>,
    /// Why a price could not be asked, and what to do about it.
    pub problems: Vec<Refusal>,
    /// True when more may bill than the sums say.
    pub at_least: bool,
}

/// Where nobody could look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct NotSeen {
    /// A whole account, or some of its regions, such as `eu-west-1 of work`.
    pub what: String,
    pub why: Refusal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Thing {
    /// Such as `disk` or `snapshot`.
    pub kind: String,
    /// The provider's own ID. Nothing while nobody knows whether the provider made what this computer asked for.
    pub id: Option<String>,
    /// The record of a bucket, a snapshot or an image that this computer keeps.
    pub record: Option<RecordId>,
    pub name: Option<String>,
    /// The account's name in the config, or else the name of the login.
    pub account: String,
    pub region: String,
    /// Whose it is, in words.
    pub whose: String,
    pub project: Option<String>,
    /// The provider's own word, such as `available`, or what the record of this computer says.
    pub state: String,
    #[schemars(with = "Option<String>")]
    pub since: Option<Timestamp>,
    /// The size that its price goes by.
    pub bytes: Option<u64>,
    /// The same in words, such as `30.0 GB`.
    pub size: Option<String>,
    /// Nothing when nobody knows it, which is not the same as free.
    pub per_hour: Option<Usd>,
    pub per_month: Option<Usd>,
    /// True when it may cost less, because the provider bills only a part of its size.
    pub at_most: bool,
    /// Who can end it and where, in a sentence.
    pub says: String,
}

impl Thing {
    /// What tells it apart from any other one: the provider's own ID, or else that of its record.
    pub fn key(&self) -> &str {
        let record = self.record.as_ref().map(RecordId::as_str);
        self.id.as_deref().or(record).unwrap_or_default()
    }

    /// The name that a person knows it by.
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| self.key())
    }

    /// With its size in words, and with what it costs. Nothing is a price that nobody knows.
    #[must_use]
    pub fn priced(self, costs: Option<Running>) -> Self {
        Self {
            size: self.bytes.map(bytes),
            per_hour: costs.map(|its| its.per_hour),
            per_month: costs.map(|its| its.per_month),
            at_most: self.at_most && costs.is_some(),
            ..self
        }
    }
}

/// Where somebody looked, and what got no answer.
#[derive(Debug, Default)]
pub struct Looked {
    pub looked_in: Vec<String>,
    pub not_seen: Vec<NotSeen>,
    pub problems: Vec<Refusal>,
    /// Whether something that this computer keeps cannot be read here.
    pub may_miss: bool,
}

/// Adds up what was found.
pub fn still_billing(mut things: Vec<Thing>, looked: Looked) -> Result<StillBilling, Refusal> {
    let Looked {
        looked_in,
        not_seen,
        mut problems,
        may_miss,
    } = looked;
    // Where nobody could look, the reason stands beside the place.
    problems.retain(|why| not_seen.iter().all(|one| one.why != *why));
    things.sort_by(|a, b| {
        b.per_month
            .cmp(&a.per_month)
            .then_with(|| (&a.account, a.key()).cmp(&(&b.account, b.key())))
    });
    let not_priced = things.iter().filter(|one| one.per_month.is_none()).count();
    Ok(StillBilling {
        per_hour: sum(things.iter().filter_map(|one| one.per_hour))?,
        per_month: sum(things.iter().filter_map(|one| one.per_month))?,
        at_least: not_priced > 0 || !not_seen.is_empty() || may_miss,
        not_priced,
        things,
        looked_in,
        not_seen,
        problems,
    })
}

#[cfg(test)]
mod tests {
    use anyrig_types::cause::Cause;

    use super::*;

    #[test]
    fn a_price_that_nobody_knows_is_never_nothing() {
        let costs = Running {
            per_hour: Usd::from_micros(7441),
            per_month: Usd::from_micros(5_000_000),
        };
        let sized = || Thing {
            bytes: Some(100 << 30),
            at_most: true,
            ..Thing::default()
        };
        let all = vec![sized().priced(None), sized().priced(Some(costs))];
        let all = still_billing(all, Looked::default()).expect("a sum");
        assert_eq!((all.per_month, all.not_priced), (costs.per_month, 1));
        assert!(all.at_least, "one of them is in no sum");
        assert_eq!(all.things[1].per_month, None);
        assert!(all.things[0].at_most && !all.things[1].at_most);
    }

    #[test]
    fn a_reason_stands_once_beside_what_nobody_saw() {
        let why = |text: &str| Refusal::new(Cause::Unreachable, text, "Try again");
        let looked = Looked {
            not_seen: vec![NotSeen {
                what: "work".to_owned(),
                why: why("no answer"),
            }],
            problems: vec![why("no answer"), why("no prices")],
            ..Looked::default()
        };
        let all = still_billing(Vec::new(), looked).expect("a sum");
        assert!(all.at_least, "nobody knows what stands there");
        assert_eq!(all.problems, [why("no prices")]);
    }
}
