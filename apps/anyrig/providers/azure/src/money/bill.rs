//! What Azure says that it cost, and what is left of the account's credit.

use anyrig_provider_contract::{
    Balance, Bill, Billing, Failure, FailureKind, Line, LineKind, Part, Tags, Thing,
};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::civil::Date;
use serde_json::{Value, json};

use crate::{
    Azure,
    call::{Caller, HOST},
    group::TAG,
    list::{parts, usd},
    refused::{Refused, unreadable},
    value::{at, path_at, text},
};

const PAGES: usize = 200;

/// Where each column stands. Azure names them in each answer, and their order is not fixed.
struct Columns {
    cost: usize,
    day: usize,
    service: usize,
    tag: Option<usize>,
    currency: usize,
}

impl Columns {
    fn read(properties: &Value, what: &str) -> Result<Self, Refused> {
        let names = at(properties, "columns").and_then(Value::as_array);
        let names = names.ok_or_else(|| unreadable(what, "it has no columns"))?;
        let find = |name: &str| {
            let is_it = |column: &Value| {
                text(column, "name").is_some_and(|its| its.eq_ignore_ascii_case(name))
            };
            names.iter().position(is_it)
        };
        let must = |name: &str| {
            find(name).ok_or_else(|| unreadable(what, &format!("it has no column {name}")))
        };
        Ok(Self {
            cost: find("PreTaxCost").map_or_else(|| must("totalCost"), Ok)?,
            day: must("UsageDate")?,
            service: must("ServiceName")?,
            tag: find("TagValue"),
            currency: must("Currency")?,
        })
    }
}

/// `20261224`, which is how a day stands in a row.
fn day(value: &Value) -> Option<Date> {
    let number = value
        .as_i64()
        .or_else(|| value.as_f64().map(|day| day as i64))?;
    let year = i16::try_from(number / 10_000).ok()?;
    let (month, day) = (number / 100 % 100, number % 100);
    Date::new(year, month.try_into().ok()?, day.try_into().ok()?).ok()
}

/// Which thing a service bills for. Disks, snapshots, images and buckets all stand under `Storage`. With the tag of
/// anyrig it is the disk of a server, or a kept thing whose own record the tag names. A bucket cannot carry a tag there,
/// so without one it may be a bucket of anyrig's as well as anything else.
fn part_of(service: &str, has_tag: bool) -> Part {
    match service {
        "Virtual Machines" => Part::Of(Thing::Server),
        "Virtual Network" => Part::Of(Thing::Address),
        "Storage" if has_tag => Part::Of(Thing::Disk),
        "Storage" => Part::Of(Thing::Bucket),
        "Bandwidth" => Part::Traffic,
        _ => Part::Other,
    }
}

fn line(row: &Value, columns: &Columns, what: &str) -> Result<Option<Line>, Failure> {
    let cell = |at: usize| row.get(at).unwrap_or(&Value::Null);
    let currency = cell(columns.currency).as_str().unwrap_or("not named");
    if currency != "USD" {
        // The caps and every sum here are in dollars, and nobody said what the other money is worth.
        let why = format!("Azure's bill is in {currency}, and anyrig adds up dollars only");
        return Err(Failure::new(FailureKind::Unsupported, why)
            .with_fix("Read it in the Azure portal, under Cost Management"));
    }
    let broken = |name: &str| unreadable(what, &format!("a row has no {name}"));
    let cost = cell(columns.cost).as_f64().ok_or_else(|| broken("cost"))?;
    let service = cell(columns.service).as_str().unwrap_or("not named");
    if cost == 0.0 {
        return Ok(None);
    }
    let amount = parts(cost.abs()).and_then(|parts| usd(parts.into()));
    let tag = columns.tag.and_then(|at| cell(at).as_str());
    let tag = tag.and_then(|tag| tag.parse::<RecordId>().ok());
    Ok(Some(Line {
        day: day(cell(columns.day)).ok_or_else(|| broken("day"))?,
        what: service.to_owned(),
        // Azure does not tell a credit apart. A cost below zero can only be money that came back.
        kind: if cost < 0.0 {
            LineKind::Refund
        } else {
            LineKind::Use
        },
        part: part_of(service, tag.is_some()),
        tag,
        // An amount below a trillionth of a dollar is none that anybody pays.
        amount: amount.unwrap_or(Usd::ZERO),
        thing: None,
    }))
}

impl Caller {
    /// The bill by day, by service and by the tag of anyrig's record.
    async fn read_bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        let what = "show the bill";
        let last = until.yesterday().ok().filter(|last| *last >= from);
        let last = last.ok_or_else(|| {
            let why = "A bill needs a first day and a later day that is not in it any more";
            Failure::new(FailureKind::Unsupported, why)
        })?;
        let body = json!({
            "type": "ActualCost",
            "timeframe": "Custom",
            "timePeriod": {
                "from": format!("{from}T00:00:00Z"),
                "to": format!("{last}T23:59:59Z"),
            },
            "dataset": {
                "granularity": "Daily",
                "aggregation": { "totalCost": { "name": "PreTaxCost", "function": "Sum" } },
                "grouping": [
                    { "type": "TagKey", "name": TAG },
                    { "type": "Dimension", "name": "ServiceName" },
                ],
            },
        });
        let mut path = format!(
            "{}/providers/Microsoft.CostManagement/query?api-version=2025-03-01",
            self.subscription()
        );
        let mut lines = Vec::new();
        for _ in 0..PAGES {
            let said = self.change("POST", &path, Some(&body), what).await;
            let said = said.map_err(may_read_costs)?.body;
            let properties = at(&said, "properties").unwrap_or(&Value::Null);
            let columns = Columns::read(properties, what)?;
            let rows = at(properties, "rows").and_then(Value::as_array);
            for row in rows.ok_or_else(|| unreadable(what, "it has no rows"))? {
                lines.extend(line(row, &columns, what)?);
            }
            match text(properties, "nextLink") {
                None | Some("") => return Ok(self.bill_of(lines)),
                Some(next) => path = path_at(next, HOST, what)?,
            }
        }
        Err(unreadable(what, "it has no end").into())
    }

    fn bill_of(&self, lines: Vec<Line>) -> Bill {
        let has_tags = lines.iter().any(|line| line.tag.is_some());
        Bill {
            lines,
            // Azure can still add to a day later on, and its answer never says that it will not.
            is_final: false,
            // Azure puts tags on the bill without a switch. Without a single one, nothing of anyrig's may have
            // been billed yet, or this kind of account leaves them out.
            tags: if has_tags {
                Tags::Seen
            } else {
                Tags::CannotTell
            },
            counted_until: None,
            as_of: self.clock.now(),
        }
    }
}

fn may_read_costs(refused: Refused) -> Failure {
    let failure = Failure::from(refused);
    if failure.kind != FailureKind::NotAllowed {
        return failure;
    }
    failure.with_fix("Give the login the role Cost Management Reader on the subscription")
}

#[async_trait]
impl Billing for Azure {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        let mut all = self.caller.credits().await?;
        all.sort_by_key(|its: &Balance| its.expires);
        Ok(all)
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        self.caller.read_bill(from, until).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(names: &[&str]) -> Value {
        let names: Vec<_> = names.iter().map(|name| json!({ "name": name })).collect();
        json!({ "columns": names })
    }

    #[test]
    fn a_row_is_read_by_the_names_of_its_columns() {
        let tag = "rec_00000000000000000000000000";
        let one = columns(&[
            "PreTaxCost",
            "UsageDate",
            "TagKey",
            "TagValue",
            "ServiceName",
            "Currency",
        ]);
        let other = columns(&[
            "Currency",
            "ServiceName",
            "TagValue",
            "UsageDate",
            "PreTaxCost",
        ]);
        let rows = [
            (
                one,
                json!([1.25, 20261224, "anyrig-tag", tag, "Virtual Machines", "USD"]),
            ),
            (
                other,
                json!(["USD", "Virtual Machines", tag, 20261224, 1.25]),
            ),
        ];
        for (columns, row) in rows {
            let columns = Columns::read(&columns, "a test").expect("columns");
            let line = line(&row, &columns, "a test")
                .expect("a row")
                .expect("a line");
            assert_eq!(line.amount, Usd::from_micros(1_250_000));
            assert_eq!(line.day, Date::new(2026, 12, 24).expect("a day"));
            assert_eq!(line.tag.expect("a tag").as_str(), tag);
        }
    }

    /// The comparison keeps what may be a bucket of anyrig's apart, and puts it on no server.
    #[test]
    fn storage_without_a_tag_may_be_a_bucket_and_with_one_it_is_none() {
        let names = [
            "PreTaxCost",
            "UsageDate",
            "TagValue",
            "ServiceName",
            "Currency",
        ];
        let columns = Columns::read(&columns(&names), "a test").expect("columns");
        let tag = "rec_00000000000000000000000000";
        for (tag, thing) in [(tag, Thing::Disk), ("", Thing::Bucket)] {
            let row = json!([1.25, 20261224, tag, "Storage", "USD"]);
            let line = line(&row, &columns, "a test").expect("a row");
            assert_eq!(line.expect("a line").part, Part::Of(thing));
        }
    }

    #[test]
    fn euros_are_never_taken_for_dollars() {
        let names = ["PreTaxCost", "UsageDate", "ServiceName", "Currency"];
        let columns = Columns::read(&columns(&names), "a test").expect("columns");
        let row = json!([1.25, 20261224, "Storage", "EUR"]);
        assert!(line(&row, &columns, "a test").is_err());
    }
}
