//! The bill. Google gives it only through a table in BigQuery that a person switches on once, and it holds
//! nothing from before that day.

pub(crate) mod table;

use anyrig_provider_contract::{
    Balance, Bill, Billing, Failure, FailureKind, Line, LineKind, Part, Tags, Thing,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};
use serde_json::{Value, json};

use crate::{GoogleCloud, billed::table::HOLD, call::refused::unreadable, server::image::number};

/// Google cuts the days of its bill by the time of California.
const ZONE: &str = "America/Los_Angeles";
/// The most that one question may read. BigQuery bills by what it reads, and a person's own table is far
/// smaller, so a larger one is refused and not paid for.
const MOST_BYTES: u64 = 1 << 30;
/// Above what the thousandth part of a TiB costs in any region.
const MOST_PRICE: Usd = Usd::from_micros(20_000);

/// Every amount is in dollars, by the rate that Google itself wrote into the row, and in micro dollars as a whole
/// number. The credits stand apart from what they pay for. The last two rows say from when and until when Google has
/// counted. They are about every project in the table, because one that costs nothing has no row of its own, and not
/// about a row for a whole month, because that would make days look counted that are not.
const QUERY: &str = "\
WITH here AS (
  SELECT *, (SELECT value FROM UNNEST(labels) WHERE key = 'anyrig-server' LIMIT 1) AS tag
  FROM `@table`
  WHERE project.id = @project
    AND usage_start_time >= TIMESTAMP(@first_day, 'America/Los_Angeles')
    AND usage_start_time < TIMESTAMP(@day_after, 'America/Los_Angeles')
), usual AS (
  SELECT usage_start_time, usage_end_time FROM `@table`
  WHERE cost_type = 'regular' AND usage_end_time <= TIMESTAMP_ADD(usage_start_time, INTERVAL 1 DAY)
)
SELECT 'cost' AS row_kind, CAST(DATE(usage_start_time, 'America/Los_Angeles') AS STRING) AS day,
  service.description AS service, sku.description AS sku, cost_type AS kind, tag,
  CAST(ROUND(SUM(cost / currency_conversion_rate) * 1000000) AS INT64) AS micros
FROM here GROUP BY 2, 3, 4, 5, 6, cost < 0
UNION ALL
SELECT 'credit', CAST(DATE(usage_start_time, 'America/Los_Angeles') AS STRING),
  service.description, credit.name, credit.type, tag,
  CAST(ROUND(SUM(credit.amount / currency_conversion_rate) * 1000000) AS INT64)
FROM here, UNNEST(credits) AS credit GROUP BY 2, 3, 4, 5, 6
UNION ALL
SELECT 'since', NULL, NULL, NULL, NULL, NULL, UNIX_SECONDS(MIN(usage_start_time)) FROM usual
UNION ALL
SELECT 'until', NULL, NULL, NULL, NULL, NULL, UNIX_SECONDS(MAX(usage_end_time)) FROM usual";

/// One row of the answer, as texts.
struct Row<'a>(Vec<Option<&'a str>>);

impl Row<'_> {
    fn read(row: &Value) -> Option<Row<'_>> {
        let cells = row["f"].as_array()?;
        let row = Row(cells.iter().map(|cell| cell["v"].as_str()).collect());
        (row.0.len() == 7).then_some(row)
    }

    fn line(&self) -> Option<Line> {
        let micros: i64 = self.0[6]?.parse().ok()?;
        let amount = Usd::from_micros(micros.unsigned_abs());
        let service = self.0[2].unwrap_or_default();
        let what = self.0[3].unwrap_or("not said");
        let kind = match (self.0[0]?, self.0[4]) {
            ("credit", _) if micros <= 0 => LineKind::Credit,
            // A credit that was taken back costs again.
            ("credit", _) => LineKind::Use,
            ("cost", _) if micros < 0 => LineKind::Refund,
            ("cost", Some("tax")) => LineKind::Tax,
            ("cost", _) => LineKind::Use,
            _ => return None,
        };
        Some(Line {
            day: self.0[1]?.parse().ok()?,
            what: format!("{service}: {what}"),
            kind,
            part: part(service, what),
            tag: self.0[5].and_then(|tag| tag.parse().ok()),
            amount,
            // The standard table does not name the single thing.
            thing: None,
        })
    }
}

/// What a line is for, by Google's own words. What is not known stays among the rest.
fn part(service: &str, what: &str) -> Part {
    let says = |words: &[&str]| words.iter().any(|word| what.contains(word));
    if says(&["Egress", "Data Transfer", "Ingress"]) {
        return Part::Traffic;
    }
    match service {
        "Cloud Storage" => Part::Of(Thing::Bucket),
        "Compute Engine" | "Networking" => {
            if says(&["Snapshot"]) {
                Part::Of(Thing::Snapshot)
            } else if says(&["Storage Image", "Storage Machine Image"]) {
                Part::Of(Thing::Image)
            } else if says(&["PD Capacity", "Hyperdisk", "Storage PD"]) {
                Part::Of(Thing::Disk)
            } else if says(&["External IP", "Static Ip", "Static IP"]) {
                Part::Of(Thing::Address)
            } else if says(&["Core", "Ram", "GPU"]) {
                Part::Of(Thing::Server)
            } else {
                Part::Other
            }
        }
        _ => Part::Other,
    }
}

#[async_trait]
impl Billing for GoogleCloud {
    /// No interface of Google tells what is left of a credit or when it ends.
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        let why = "Google does not tell a program what is left of a credit, or when it ends";
        Err(Failure::new(FailureKind::Unsupported, why).with_fix(
            "Look at https://console.cloud.google.com/billing/credits and give anyrig its amount and its last \
             day. The bill shows what was used of it since then",
        ))
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        let table = self.bill_table().await?;
        let project = self.caller.login.project().await?;
        let text = |name: &str, value: &str| {
            json!({
                "name": name,
                "parameterType": {"type": "STRING"},
                "parameterValue": {"value": value},
            })
        };
        let mut body = json!({
            "query": QUERY.replace("@table", &table.name),
            "useLegacySql": false,
            "location": table.place,
            "parameterMode": "NAMED",
            "queryParameters": [
                text("project", project),
                text("first_day", &from.to_string()),
                text("day_after", &until.to_string()),
            ],
            "dryRun": true,
        });
        // First only how much it would read. That costs nothing.
        let right = "bigquery.jobs.create";
        let said = self.query(&body).await?;
        let bytes = number(&said["totalBytesProcessed"]);
        let bytes = bytes.ok_or_else(|| unreadable(right, "it does not say what it would read"))?;
        if bytes > MOST_BYTES {
            let why = format!(
                "The bill would make BigQuery read {} MiB, and anyrig lets one question read {} MiB",
                bytes >> 20,
                MOST_BYTES >> 20
            );
            return Err(Failure::new(FailureKind::Unsupported, why).with_fix(
                "Look at it in Google's console: https://console.cloud.google.com/billing",
            ));
        }
        body["dryRun"] = json!(false);
        body["maximumBytesBilled"] = json!(MOST_BYTES.to_string());
        body["maxResults"] = json!(5000);
        body["timeoutMs"] = json!(HOLD);
        let said = self.query(&body).await?;
        let rows = self.rows(said, &table.place).await?;
        let mut lines = Vec::new();
        let (mut first, mut counted_until) = (None, None);
        for row in &rows {
            let broken = || unreadable(right, "a row in it is broken");
            let row = Row::read(row).ok_or_else(broken)?;
            if let Some(edge @ ("since" | "until")) = row.0[0] {
                let at = row.0[6].map(|at| at.parse().map_err(|_| broken()));
                let at = at
                    .transpose()?
                    .and_then(|at| Timestamp::from_second(at).ok());
                if edge == "since" {
                    first = at;
                } else {
                    counted_until = at;
                }
                continue;
            }
            let line = row.line().ok_or_else(broken)?;
            // Less than a millionth of a dollar in a day says nothing.
            if line.amount > Usd::ZERO {
                lines.push(line);
            }
        }
        self.is_whole(from, &table, first).await?;
        Ok(Bill {
            lines,
            // Google adds and corrects rows for weeks and marks no row as the last one.
            is_final: false,
            // A server's labels are in this table without anything to switch on.
            tags: Tags::Seen,
            // An empty table has counted nothing, and without a word here all of it would look counted.
            counted_until: counted_until.or(table.made_at),
            as_of: self.caller.clock.now(),
        })
    }

    fn zone(&self) -> &'static str {
        ZONE
    }

    fn price_of_asking(&self) -> Usd {
        MOST_PRICE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: [&str; 7]) -> Value {
        json!({"f": cells.map(|v| json!({"v": if v.is_empty() { Value::Null } else { json!(v) }}))})
    }

    #[test]
    fn the_question_asks_for_the_label_that_a_start_writes() {
        assert!(QUERY.contains(&format!("'{}'", crate::server::labels::SERVER)));
    }

    #[test]
    fn a_credit_takes_away_and_a_cost_adds() {
        let read = |cells| {
            let row = row(cells);
            Row::read(&row).and_then(|row| row.line()).expect("a line")
        };
        let day = "2026-12-01";
        let compute = "Compute Engine";
        let core = "E2 Instance Core running in Americas";
        let cost = read(["cost", day, compute, core, "regular", "", "1500000"]);
        assert_eq!(
            (cost.kind, cost.amount),
            (LineKind::Use, Usd::from_micros(1_500_000))
        );
        assert_eq!(cost.part, Part::Of(Thing::Server));
        let credit = read([
            "credit",
            day,
            compute,
            "Free Trial",
            "PROMOTION",
            "",
            "-1500000",
        ]);
        assert_eq!(
            (credit.kind, credit.amount),
            (LineKind::Credit, cost.amount)
        );
        let back = read(["cost", day, compute, core, "adjustment", "", "-5"]);
        assert_eq!(back.kind, LineKind::Refund);
        let tax = read(["cost", day, "Invoice", "Tax", "tax", "", "7"]);
        assert_eq!((tax.kind, tax.part), (LineKind::Tax, Part::Other));
        assert!(
            Row::read(&row(["cost", "", "", "", "", "", ""]))
                .is_some_and(|row| row.line().is_none())
        );
    }
}
