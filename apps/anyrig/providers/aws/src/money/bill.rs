//! AWS's own bill, from Cost Explorer. Each question there costs a cent, and one that failed perhaps too. So nothing
//! here asks twice, and whoever calls it asks only when a person wants it and keeps the answer.

use anyrig_provider_contract::{Bill, Failure, FailureKind, Tags};
use anyrig_types::money::Usd;
use jiff::civil::Date;
use serde_json::{Value, json};

use super::lines::{Sum, other_line, used_line};
use crate::{
    call::Caller,
    refused::{Refused, unreadable},
    server::SERVER,
    tags::KEPT,
};

/// All pages of one bill together. One with more is not read further, because each page costs a cent.
const PAGES: u64 = 9;
/// Each page, and one question about the tags.
pub(super) const MOST: Usd = Usd::from_micros((PAGES + 1) * 10_000);
const PLACE: (&str, &str) = ("us-east-1", "ce");
const RIGHT: &str = "ce:GetCostAndUsage";
/// What is asked for apart, because it belongs to nothing that anyrig makes.
const APART: [&str; 3] = ["Credit", "Refund", "Tax"];

/// What the questions for one bill have in common.
struct Reading {
    /// How many pages may still be asked for.
    pages: u64,
    is_final: bool,
}

impl Caller {
    /// By day and by the tag of the record, so that a difference from the estimate can be found. The second group is
    /// AWS's word for what was used, because that tells a disk from traffic, which the name of the service does not.
    ///
    /// AWS sums by one tag at a time, and what is kept has another one than a server. So once a person has switched that
    /// one on, what was used comes in two parts: all without it by the tag of the servers, and all with it by that tag
    /// itself. Each sum is in exactly one of them.
    ///
    /// A bill that cannot be read whole is no bill: a sum with a page missing would look like a small one.
    pub(super) async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        if from >= until {
            let why = format!("A bill from {from} up to {until} has no day in it");
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        let apart = json!({ "Dimensions": { "Key": "RECORD_TYPE", "Values": APART } });
        let used = json!({ "Not": &apart });
        // In an organization only the main account may ask this, and the bill of the others is right without it. One
        // question after another, so that a login without the right pays for no more than two.
        let tags = self.tags().await.unwrap_or(Tags::CannotTell);
        let parts = if tags == Tags::Seen {
            let without = json!({ "Tags": { "Key": KEPT, "MatchOptions": ["ABSENT"] } });
            let with = json!({ "Not": &without });
            vec![
                (SERVER, json!({ "And": [&used, without] })),
                (KEPT, json!({ "And": [&used, with] })),
            ]
        } else {
            vec![(SERVER, used)]
        };
        let by = |key: &str| json!({ "Type": "DIMENSION", "Key": key });
        let mut reading = Reading {
            pages: PAGES,
            is_final: true,
        };
        let span = (from, until);
        let mut lines = Vec::new();
        for (key, filter) in parts {
            let tag = json!({ "Type": "TAG", "Key": key });
            let sums = self.sums(span, &filter, [tag, by("USAGE_TYPE")], &mut reading);
            for sum in sums.await? {
                lines.extend(used_line(key, sum).map_err(broken)?);
            }
        }
        let groups = [by("RECORD_TYPE"), by("SERVICE")];
        let others = self.sums(span, &apart, groups, &mut reading).await?;
        for sum in others {
            lines.extend(other_line(sum).map_err(broken)?);
        }
        Ok(Bill {
            lines,
            is_final: reading.is_final,
            tags,
            // AWS renews the numbers up to three times a day and does not say how far they go.
            counted_until: None,
            as_of: self.clock.now(),
        })
    }

    /// Whether AWS sums by the two tags. A person has to switch each on, and it works only from then on.
    async fn tags(&self) -> Result<Tags, Refused> {
        let asked = json!({ "TagKeys": [SERVER, KEPT] });
        let target = "AWSInsightsIndexService.ListCostAllocationTags";
        let answer = self.json(PLACE, target, &asked).await?;
        let tags = answer.get("CostAllocationTags").and_then(Value::as_array);
        let right = "ce:ListCostAllocationTags";
        let tags = tags.ok_or_else(|| unreadable(right, "it has no list of tags"))?;
        let state = |key: &str| {
            let own = tags.iter().find(|tag| tag["TagKey"] == key);
            own.map(|tag| tag["Status"].as_str().unwrap_or_default())
        };
        let console = "In AWS's Billing console open Cost allocation tags";
        Ok(match (state(SERVER), state(KEPT)) {
            (Some("Active"), Some("Active")) => Tags::Seen,
            (Some("Active"), _) => Tags::SeenOfServers {
                fix: format!(
                    "{console}, tick {KEPT} and choose Activate, so that the bill names what is kept too. AWS shows a \
                     tag there up to a day after the first bucket, snapshot or image with it"
                ),
            },
            (Some("Inactive") | None, _) => Tags::NotSwitchedOn {
                fix: format!(
                    "{console}, tick {SERVER} and {KEPT}, and choose Activate. AWS shows a tag there up to a day after \
                     the first server, or the first kept thing, with it"
                ),
            },
            (Some(_), _) => Tags::CannotTell,
        })
    }

    async fn sums(
        &self,
        (from, until): (Date, Date),
        filter: &Value,
        groups: [Value; 2],
        reading: &mut Reading,
    ) -> Result<Vec<Sum>, Refused> {
        let mut asked = json!({
            "TimePeriod": { "Start": from.to_string(), "End": until.to_string() },
            "Granularity": "DAILY",
            "Metrics": ["UnblendedCost"],
            "GroupBy": groups,
            "Filter": filter,
        });
        let target = "AWSInsightsIndexService.GetCostAndUsage";
        let mut all = Vec::new();
        while reading.pages > 0 {
            reading.pages -= 1;
            let answer = self.json(PLACE, target, &asked).await?;
            let days = answer.get("ResultsByTime").and_then(Value::as_array);
            for day in days.ok_or_else(|| unreadable(RIGHT, "it has no ResultsByTime"))? {
                // Without the word it may change, so it is not final.
                reading.is_final &= day["Estimated"] == Value::Bool(false);
                all.extend(sums(day).map_err(|why| unreadable(RIGHT, &why))?);
            }
            let next = answer.get("NextPageToken").and_then(Value::as_str);
            let Some(next) = next.filter(|next| !next.is_empty()) else {
                return Ok(all);
            };
            asked["NextPageToken"] = json!(next);
        }
        Err(unreadable(
            RIGHT,
            "it has more pages than anyrig pays for. Ask for fewer days",
        ))
    }
}

fn broken(why: String) -> Failure {
    unreadable(RIGHT, &why).failure
}

fn sums(day: &Value) -> Result<Vec<Sum>, String> {
    let start = day.pointer("/TimePeriod/Start").and_then(Value::as_str);
    let start: Date = start
        .and_then(|start| start.parse().ok())
        .ok_or("a part of it has no day")?;
    let groups = day.get("Groups").and_then(Value::as_array);
    let mut all = Vec::new();
    for group in groups.ok_or("a day in it has no Groups")? {
        let keys = group.get("Keys").and_then(Value::as_array);
        let keys: Vec<_> = keys
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let [first, second] = keys.as_slice() else {
            return Err(format!("a sum in it has {} keys", keys.len()));
        };
        let cost = group.pointer("/Metrics/UnblendedCost");
        let word = |name: &str| cost.and_then(|cost| cost.get(name)?.as_str());
        let unit = word("Unit").ok_or("a sum in it has no currency")?;
        if unit != "USD" {
            return Err(format!("it is in {unit}, and anyrig counts only in USD"));
        }
        all.push(Sum {
            day: start,
            keys: [first.to_string(), second.to_string()],
            amount: word("Amount")
                .ok_or("a sum in it has no amount")?
                .to_owned(),
        });
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bill_in_another_currency_is_refused() {
        let day = json!({
            "TimePeriod": { "Start": "2026-12-01", "End": "2026-12-02" },
            "Groups": [{ "Keys": ["a", "b"], "Metrics": { "UnblendedCost": { "Amount": "1", "Unit": "CNY" } } }],
        });
        assert!(sums(&day).is_err_and(|why| why.contains("CNY")));
    }
}
