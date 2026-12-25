//! What is reserved already, and what an hour costs under a contract. Nobody can buy one here.

use anyrig_provider_contract::{Failure, FailureKind, Gets, Reservation};
use anyrig_types::money::Usd;
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    call::Caller,
    group::region,
    list::{Line, parts, single, usd},
    refused::Refused,
    size::is_size,
    value::{at, text, time},
};

/// Azure asks the terms of a reservation in years, and the list has its price for the whole of them.
const TERMS: [(&str, u128); 2] = [("1 Year", 8_760), ("3 Years", 26_280)];
const PLANS: [&str; 2] = ["1 Year", "3 Years"];

fn reservation(value: &Value) -> Option<Reservation> {
    let of = |path: &str| text(value, path);
    if of("properties/reservedResourceType") != Some("VirtualMachines") {
        return None;
    }
    let count = at(value, "properties/quantity").and_then(Value::as_u64);
    let ends = time(value, "properties/expiryDateTime").or_else(|| {
        // Some answers hold only the day.
        let day: jiff::civil::Date = of("properties/expiryDate")?.parse().ok()?;
        jiff::tz::TimeZone::UTC
            .to_timestamp(day.to_datetime(jiff::civil::Time::midnight()))
            .ok()
    });
    Some(Reservation {
        id: of("id")?.to_owned(),
        kind: match of("properties/provisioningState") {
            Some(state) => format!("reservation, {state}"),
            None => "reservation".to_owned(),
        },
        region: of("location").map(str::to_owned),
        server_type: of("sku/name").map(str::to_owned),
        count: count.and_then(|count| count.try_into().ok()),
        // Azure tells how much of it is used only for days that are over.
        used: None,
        ends,
        price_per_hour: None,
        holds_machines: false,
        // Azure takes it off the price of whatever fits, and who else uses it today nobody can tell.
        gets: if of("properties/provisioningState").is_none_or(|state| state == "Succeeded") {
            Gets::Perhaps
        } else {
            Gets::Never
        },
    })
}

/// What an hour costs under a contract of this length. The list says "1 Hour" and means the whole term.
fn reserved_hour(lines: &[Line], term: (&str, u128)) -> Option<Usd> {
    let fits = lines.iter().filter(|line| {
        line.kind.as_deref() == Some("Reservation")
            && line.reservation_term.as_deref() == Some(term.0)
            && line.currency_code.as_deref() == Some("USD")
            && !line.product().contains("Windows")
    });
    let whole = single(fits.filter_map(|line| parts(line.retail_price?)))?;
    usd(u128::from(whole).div_ceil(term.1))
}

fn plan_hour(lines: &[Line], term: &str, now: Timestamp) -> Option<Usd> {
    let usual = lines.iter().filter(|line| {
        let says = |word: &str| line.meter().contains(word) || line.sku().contains(word);
        line.price("1 Hour", now).is_some()
            && !line.product().contains("Windows")
            && !line.product().contains("Cloud Services")
            && !says("Spot")
            && !says("Low Priority")
    });
    let plans = usual
        .filter_map(|line| line.savings_plan.as_ref())
        .flatten();
    let plans = plans.filter(|plan| plan.term.as_deref() == Some(term));
    usd(single(plans.filter_map(|plan| parts(plan.retail_price?)))?.into())
}

impl Caller {
    /// The prices under a contract, for each length that Azure sells. Nobody can buy one here.
    async fn contracts(&self, place: &str, size: &str) -> Result<Vec<Reservation>, Refused> {
        let place = region(place)?;
        let filter = format!(
            "serviceName eq 'Virtual Machines' and armRegionName eq '{place}' and armSkuName eq '{size}'"
        );
        let lines = self.lines(&filter).await?;
        let now = self.clock.now();
        let offer = |kind: String, price: Option<Usd>| {
            price.map(|price| Reservation {
                id: format!("{place}/{size}/{kind}"),
                kind,
                region: Some(place.to_owned()),
                server_type: Some(size.to_owned()),
                // Nothing of it is there: this is only what it would cost.
                count: Some(0),
                used: None,
                ends: None,
                price_per_hour: Some(price),
                holds_machines: false,
                gets: Gets::Never,
            })
        };
        let reserved = TERMS.into_iter().filter_map(|term| {
            offer(
                format!("price of a reservation for {}", term.0),
                reserved_hour(&lines, term),
            )
        });
        let plans = PLANS.into_iter().filter_map(|term| {
            offer(
                format!("price of a savings plan for {term}"),
                plan_hour(&lines, term, now),
            )
        });
        Ok(reserved.chain(plans).collect())
    }

    /// What this login may see of the tenant's reservations, and what one would cost for the sizes among them.
    pub(super) async fn reserved(&self, place: &str) -> Result<Vec<Reservation>, Failure> {
        let place = region(place)?;
        let path = "/providers/Microsoft.Capacity/reservations?api-version=2022-11-01";
        let all = self.all(path, "list the reservations").await.map_err(|no| {
            let is_right = no.failure.kind == FailureKind::NotAllowed;
            match Failure::from(no) {
                // "Not known" and never "none", because one may be there that this login cannot see.
                why if is_right => Failure::new(
                    FailureKind::NotAllowed,
                    "This login may not see the reservations at Azure, so nobody can tell whether there are any",
                )
                .with_fix(format!("Give it the role Reservations Reader. {}", why.message)),
                why => why,
            }
        })?;
        let mut here: Vec<_> = all
            .iter()
            .filter_map(reservation)
            .filter(|its| {
                its.region
                    .as_deref()
                    .is_none_or(|its| its.eq_ignore_ascii_case(place))
            })
            .collect();
        let mut sizes: Vec<_> = here
            .iter()
            .filter_map(|its| its.server_type.clone())
            .collect();
        sizes.retain(|size| is_size(size));
        sizes.sort();
        sizes.dedup();
        for size in sizes {
            here.extend(self.contracts(place, &size).await?);
        }
        Ok(here)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
    fn the_price_of_a_reservation_is_for_its_whole_term() {
        let lines = [
            line(
                json!({ "type": "Reservation", "reservationTerm": "1 Year", "retailPrice": 519.0,
                "unitOfMeasure": "1 Hour" }),
            ),
            line(
                json!({ "type": "Consumption", "retailPrice": 0.096, "unitOfMeasure": "1 Hour",
                "savingsPlan": [{ "term": "1 Year", "retailPrice": 0.0658368 }] }),
            ),
        ];
        // $519 over 8,760 hours, rounded up.
        assert_eq!(
            reserved_hour(&lines, TERMS[0]),
            Some(Usd::from_micros(59_247))
        );
        assert_eq!(reserved_hour(&lines, TERMS[1]), None);
        let now = "2026-01-01T00:00:00Z".parse().expect("a time");
        assert_eq!(
            plan_hour(&lines, PLANS[0], now),
            Some(Usd::from_micros(65_837))
        );
    }
}
