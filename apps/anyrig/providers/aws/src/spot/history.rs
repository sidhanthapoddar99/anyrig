//! What Spot cost over time. AWS keeps 90 days of it and tells them for free.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind, PricePoint};
use jiff::{SignedDuration, Timestamp};

use crate::{
    call::{Caller, param},
    price::{amount, usd},
    refused::Refused,
    tags, xml,
};

const KEPT: SignedDuration = SignedDuration::from_hours(90 * 24);
const LINUX: &str = "Linux/UNIX";

/// A price of one zone that holds until the next one there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    at: Timestamp,
    zone: String,
    price: u64,
}

impl Caller {
    pub(crate) async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Refused> {
        let now = self.clock.now();
        if since > now || now.duration_since(since) > KEPT {
            let why = "AWS keeps the prices of Spot for 90 days, and asked was for another time";
            let failure = Failure::new(FailureKind::Unsupported, why);
            return Err(failure.with_fix("Ask for the last 90 days or less").into());
        }
        let params = vec![
            param("InstanceType.1", server_type),
            param("ProductDescription.1", LINUX),
            param("StartTime", tags::time(since)),
            param("EndTime", tags::time(now)),
            param("MaxResults", "1000"),
        ];
        let read = |root: roxmltree::Node<'_, '_>| {
            let mut changes = Vec::new();
            for item in xml::items(root, "spotPriceHistorySet")? {
                if xml::needed(item, "instanceType")? != server_type
                    || xml::needed(item, "productDescription")? != LINUX
                {
                    return Err("it is about another type".to_owned());
                }
                let (at, price) = (
                    xml::needed(item, "timestamp")?,
                    xml::needed(item, "spotPrice")?,
                );
                changes.push(Change {
                    at: at.parse().map_err(|_| format!("its timestamp is {at}"))?,
                    zone: xml::needed(item, "availabilityZone")?.to_owned(),
                    price: amount(price).ok_or_else(|| format!("its spotPrice is {price}"))?,
                });
            }
            Ok(changes)
        };
        let action = "DescribeSpotPriceHistory";
        let changes = self.all(region, action, params, read).await?;
        Ok(points(changes, since))
    }
}

/// The lowest and the highest price over all zones, at each moment when one of them changed. The last change of a zone
/// before the start held at the start. A zone without a price so far is not in it.
fn points(mut changes: Vec<Change>, since: Timestamp) -> Vec<PricePoint> {
    changes.sort_by(|a, b| (a.at, &a.zone).cmp(&(b.at, &b.zone)));
    let mut now: BTreeMap<String, u64> = BTreeMap::new();
    let mut points: Vec<PricePoint> = Vec::new();
    for change in changes {
        let at = change.at.max(since);
        now.insert(change.zone, change.price);
        let (Some(lowest), Some(highest)) = (now.values().min(), now.values().max()) else {
            continue;
        };
        let point = PricePoint {
            at,
            lowest: usd(*lowest),
            highest: usd(*highest),
        };
        match points.last_mut() {
            Some(last) if last.at == at => *last = point,
            _ => points.push(point),
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use anyrig_types::money::Usd;

    use super::*;

    #[test]
    fn a_price_holds_until_the_next_change_in_its_zone() {
        let at = |hour: i64| Timestamp::UNIX_EPOCH + SignedDuration::from_hours(hour);
        let change = |hour, zone: &str, cents: u64| Change {
            at: at(hour),
            zone: zone.to_owned(),
            price: cents * 10_000_000_000,
        };
        let changes = vec![
            change(12, "a", 5),
            change(1, "a", 3),
            change(2, "b", 4),
            change(14, "b", 2),
        ];
        let found: Vec<_> = points(changes, at(10))
            .iter()
            .map(|point| (point.at, point.lowest, point.highest))
            .collect();
        let cents = |cents: u64| Usd::from_micros(cents * 10_000);
        assert_eq!(
            found,
            [
                (at(10), cents(3), cents(4)),
                (at(12), cents(4), cents(5)),
                (at(14), cents(2), cents(5)),
            ]
        );
    }
}
