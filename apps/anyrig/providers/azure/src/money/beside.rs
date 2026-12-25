//! What is paid beside a server: disks, addresses, copies, buckets and traffic.

use anyrig_provider_contract::{Beside, Failure};
use anyrig_types::money::Usd;
use jiff::Timestamp;

use crate::{
    call::Caller,
    group::region,
    list::{Line, parts, usd},
};

impl Caller {
    pub(super) async fn beside(&self, place: &str) -> Result<Beside, Failure> {
        let place = region(place)?;
        let traffic = format!("serviceName eq 'Bandwidth' and armRegionName eq '{place}'");
        let (prices, traffic) = tokio::try_join!(self.prices(place), self.lines(&traffic))?;
        // One that the list does not have for certain is not known, and the others still are.
        let (kept, bucket) = tokio::join!(self.kept_gib_month(place), self.bucket_month(place));
        let kept = kept.ok();
        Ok(Beside {
            snapshot_gib_month: kept,
            image_gib_month: kept,
            bucket_gib_month: bucket.ok(),
            disk_gib_month: prices.disk_gib_month(),
            address_hour: prices.address_hour(),
            traffic_out: steps(&traffic, self.clock.now()).unwrap_or_default(),
        })
    }
}

/// The steps of the price for traffic out of Azure over its own network, which is what an address here uses.
/// `None` when a step has two prices.
fn steps(lines: &[Line], now: Timestamp) -> Option<Vec<(u64, Usd)>> {
    let mut steps: Vec<(u64, Usd)> = Vec::new();
    let fits = lines.iter().filter(|line| {
        line.meter() == "Standard Data Transfer Out"
            && line.product() == "Rtn Preference: MGN"
            && line.kind.as_deref() == Some("Consumption")
            && line.currency_code.as_deref() == Some("USD")
            && line.unit_of_measure.as_deref() == Some("1 GB")
            && line.effective_start_date.is_some_and(|start| start <= now)
            && line.effective_end_date.is_none_or(|end| end > now)
    });
    for line in fits {
        let from = line.tier_minimum_units? as u64;
        let price = match line.retail_price? {
            // The first step is free, and the list says so with a zero.
            0.0 => Usd::ZERO,
            price => usd(parts(price)?.into())?,
        };
        match steps.iter().find(|(its, _)| *its == from) {
            Some((_, its)) if *its != price => return None,
            Some(_) => {}
            None => steps.push((from, price)),
        }
    }
    steps.sort_unstable();
    Some(steps)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn line(more: Value) -> Line {
        let mut line = json!({
            "currencyCode": "USD", "effectiveStartDate": "2020-01-01T00:00:00Z", "tierMinimumUnits": 0.0,
        });
        for (name, value) in more.as_object().expect("fields") {
            line[name] = value.clone();
        }
        serde_json::from_value(line).expect("a line")
    }

    #[test]
    fn a_step_with_two_prices_makes_traffic_unknown() {
        let now = "2026-01-01T00:00:00Z".parse().expect("a time");
        let step = |from: f64, price: f64| {
            line(
                json!({ "type": "Consumption", "meterName": "Standard Data Transfer Out",
                "productName": "Rtn Preference: MGN", "unitOfMeasure": "1 GB",
                "tierMinimumUnits": from, "retailPrice": price }),
            )
        };
        let good = [step(100.0, 0.087), step(0.0, 0.0)];
        let wanted = vec![(0, Usd::ZERO), (100, Usd::from_micros(87_000))];
        assert_eq!(steps(&good, now), Some(wanted));
        assert_eq!(steps(&[step(0.0, 0.0), step(0.0, 0.1)], now), None);
    }
}
