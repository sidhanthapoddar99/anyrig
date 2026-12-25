//! What costs money although no server runs: kept disks, snapshots, images, addresses and buckets. It is only
//! for looking. Nothing here is offered for deletion, because a tag proves nothing.

use anyrig_caps::sum;
use anyrig_provider_contract::Beside;
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    words::{bytes, cost, price},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

const GIB: u128 = 1 << 30;
/// The hours of the shortest month. A price for a month that is divided by them is never too low.
const HOURS_OF_A_MONTH: u64 = 28 * 24;
/// The hours of the longest one, so that what a month costs is never too low either.
const HOURS_IN_A_MONTH: u64 = 31 * 24;

/// Everything beside the servers on the accounts that were asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct StillBilling {
    /// The most expensive first, and then those whose price nobody knows.
    pub things: Vec<Thing>,
    /// What those with a known price cost together.
    pub per_hour: Usd,
    /// The same for a month of 31 days.
    pub per_month: Usd,
    /// How many have no known price. They are never counted as free.
    pub not_priced: usize,
    /// The accounts and regions that answered. Nobody looked into any other one, so what stands there is not here.
    pub looked_in: Vec<String>,
    /// The accounts and regions that gave no answer, or have none to give. More may stand there.
    pub not_seen: Vec<String>,
    /// Why, and what to do about it.
    pub problems: Vec<Refusal>,
    /// True when more may bill than the sums say.
    pub at_least: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Thing {
    /// Such as `disk` or `snapshot`.
    pub kind: String,
    pub id: String,
    pub name: Option<String>,
    /// The account's name in the config.
    pub account: String,
    pub region: String,
    /// Whose it is, in words.
    pub whose: String,
    pub project: Option<String>,
    /// The provider's own word, such as `available`.
    pub state: String,
    #[schemars(with = "Option<String>")]
    pub since: Option<Timestamp>,
    pub bytes: Option<u64>,
    /// The same in words, such as `30.0 GB`.
    pub size: Option<String>,
    /// Nothing when nobody knows it, which is not the same as free.
    pub per_hour: Option<Usd>,
    pub per_month: Option<Usd>,
    /// True when it may cost less, because the provider bills only a part of its size.
    pub at_most: bool,
    /// The price in words, such as `at most $1.61 a month`, or that nobody knows it.
    pub says: String,
}

/// What the price of a thing goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Price {
    Disk,
    Address,
    Snapshot,
    Image,
    Bucket,
}

/// What an hour of it costs by the provider's list. Nothing when the list or the size is not known.
pub fn price_of(kind: Price, bytes: Option<u64>, list: &Beside) -> Option<Usd> {
    let month = match kind {
        Price::Address => return list.address_hour,
        Price::Disk => list.disk_gib_month,
        Price::Snapshot => list.snapshot_gib_month,
        Price::Image => list.image_gib_month,
        Price::Bucket => list.bucket_gib_month,
    }?;
    // Both steps round up, so that nothing with a size ever costs nothing.
    let all = u128::from(month.micros()) * u128::from(bytes?);
    let hour = all.div_ceil(GIB * u128::from(HOURS_OF_A_MONTH));
    u64::try_from(hour).ok().map(Usd::from_micros)
}

/// A month of this price.
fn month(per_hour: Usd) -> Option<Usd> {
    per_hour
        .micros()
        .checked_mul(HOURS_IN_A_MONTH)
        .map(Usd::from_micros)
}

impl Thing {
    /// Fills in what follows from its price and its size.
    fn priced(mut self) -> Self {
        self.size = self.bytes.map(bytes);
        self.per_month = self.per_hour.and_then(month);
        self.says = match (self.per_hour, self.per_month) {
            (Some(hour), Some(month)) => {
                let at_most = if self.at_most { "at most " } else { "" };
                format!("{at_most}{} a month, {}", cost(month), price(hour))
            }
            _ => "price not known".to_owned(),
        };
        self
    }
}

/// Adds up what was found. `looked_in` names what answered, and `not_seen` what did not.
pub fn still_billing(
    things: Vec<Thing>,
    looked_in: Vec<String>,
    not_seen: Vec<String>,
    problems: Vec<Refusal>,
) -> Result<StillBilling, Refusal> {
    let mut things: Vec<_> = things.into_iter().map(Thing::priced).collect();
    things.sort_by(|a, b| {
        b.per_hour
            .cmp(&a.per_hour)
            .then_with(|| (&a.account, &a.id).cmp(&(&b.account, &b.id)))
    });
    let not_priced = things.iter().filter(|one| one.per_month.is_none()).count();
    Ok(StillBilling {
        per_hour: sum(things.iter().filter_map(|one| one.per_hour))?,
        per_month: sum(things.iter().filter_map(|one| one.per_month))?,
        at_least: not_priced > 0 || !not_seen.is_empty(),
        not_priced,
        things,
        looked_in,
        not_seen,
        problems,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_that_nobody_knows_is_never_nothing() {
        let list = Beside {
            snapshot_gib_month: Usd::parse("0.05"),
            address_hour: Usd::parse("0.005"),
            ..Beside::default()
        };
        let size = Some(100 << 30);
        // 5 dollars over 672 hours, rounded up.
        assert_eq!(
            price_of(Price::Snapshot, size, &list),
            Some(Usd::from_micros(7441))
        );
        assert_eq!(price_of(Price::Snapshot, None, &list), None);
        assert_eq!(price_of(Price::Disk, size, &list), None);
        assert_eq!(price_of(Price::Address, None, &list), Usd::parse("0.005"));
        let found = still_billing(Vec::new(), Vec::new(), vec!["work".to_owned()], Vec::new());
        assert!(found.expect("a sum").at_least);
    }
}
