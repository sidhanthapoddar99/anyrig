//! What is left on the account, and what Vast.ai says that the rentals cost.

use anyrig_provider_contract::{
    Amount, Balance, Bill, Billing, Failure, FailureKind, Line, LineKind, Part, Tags, Thing,
};
use anyrig_types::{money::Usd, words::clean};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp, ToSpan, civil::Date, tz::TimeZone};
use serde_json::{Value, json};

use crate::{
    VastAi,
    call::{BETWEEN, CHARGES, Caller, encoded},
    instance::{Rental, moment},
    money,
    refused::{Refused, unreadable},
};

/// The most that a page of charges is asked to hold.
const PAGE: usize = 100;
/// More pages than one day fills.
const PAGES: usize = 100;
/// The most days of one bill. Each of them is asked for alone.
const DAYS: usize = 92;
/// How far a charge may reach over its day, for the seconds at midnight.
const OVER: SignedDuration = SignedDuration::from_secs(1);

#[async_trait]
impl Billing for VastAi {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        let account = self.caller.account().await?;
        let credit = account.credit.ok_or_else(|| {
            let why = "Vast.ai does not say how much credit is left";
            Failure::new(FailureKind::NoAnswer, why)
        })?;
        let now = self.caller.clock.now();
        // It is only beside the credit, so without it the credit still counts.
        let per_hour = self.caller.rentals().await.ok();
        let per_hour = per_hour.and_then(|all| running_cost(&all)).map(Amount::Usd);
        let name = if account.refills {
            "credit, which refills itself from a card"
        } else {
            "credit"
        };
        Ok(vec![Balance {
            id: account.id,
            name: name.to_owned(),
            left: Amount::Usd(credit),
            first: None,
            only_for: Vec::new(),
            per_hour,
            expires: None,
            as_of: now,
        }])
    }

    /// The charges of each day, by rental and by part. Each day is asked for alone, because nobody has written
    /// down to which day a charge over several of them belongs.
    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        let days: Vec<_> = from
            .series(1.day())
            .take_while(|day| *day < until)
            .collect();
        if days.len() > DAYS {
            let why =
                format!("A bill of Vast.ai is asked for day by day, at most {DAYS} days at once");
            return Err(Failure::new(FailureKind::Unsupported, why).with_fix("Ask for fewer days"));
        }
        let now = self.caller.clock.now();
        let mut lines = Vec::new();
        for (i, day) in days.into_iter().enumerate() {
            let (begins, ends) = bounds(day)?;
            if begins > now {
                break;
            }
            if i > 0 {
                self.caller.clock.sleep(BETWEEN).await;
            }
            lines.extend(self.caller.charges(day, begins, ends).await?);
        }
        if lines.is_empty() {
            self.nothing_ran(until).await?;
        }
        Ok(Bill {
            lines,
            // Vast.ai does not say when a day is closed.
            is_final: false,
            // A charge names its rental by the number and not by the label.
            tags: Tags::CannotTell,
            counted_until: None,
            as_of: now,
        })
    }
}

impl VastAi {
    /// Refuses when a rental that is still there was started before this day, and yet no charge came. Then the
    /// charges were asked for in a way that Vast.ai does not mean, and "nothing billed" would be wrong.
    async fn nothing_ran(&self, until: Date) -> Result<(), Failure> {
        let (ends, _) = bounds(until)?;
        let all = self.caller.rentals().await?;
        let ran = |one: &&Rental| one.started_at.is_none_or(|started_at| started_at < ends);
        match all.iter().find(ran) {
            None => Ok(()),
            Some(one) => {
                let why = format!(
                    "Vast.ai shows no charge up to {until}, and rental {} was there before that",
                    one.id
                );
                Err(Failure::new(FailureKind::NoAnswer, why)
                    .with_fix("Look at https://cloud.vast.ai/billing/"))
            }
        }
    }
}

/// What the running rentals cost in an hour, or nothing when one of them does not say it.
fn running_cost(all: &[Rental]) -> Option<Usd> {
    let mut running = all.iter().filter(|one| one.runs());
    running.try_fold(Usd::ZERO, |sum, one| sum.checked_add(one.price?))
}

fn bounds(day: Date) -> Result<(Timestamp, Timestamp), Failure> {
    let begins = |day: Date| TimeZone::UTC.to_timestamp(day.at(0, 0, 0, 0));
    let both = begins(day).and_then(|from| Ok((from, begins(day.tomorrow()?)?)));
    both.map_err(|why| Failure::new(FailureKind::Unsupported, format!("{day}: {why}")))
}

impl Caller {
    async fn charges(
        &self,
        day: Date,
        begins: Timestamp,
        ends: Timestamp,
    ) -> Result<Vec<Line>, Refused> {
        let filter = json!({
            "day": { "gte": begins.as_second(), "lte": ends.as_second() - 1 },
        });
        let first = format!(
            "/api/v0/charges/?limit={PAGE}&select_filters={}",
            encoded(&filter.to_string())
        );
        let mut lines = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let after = next.as_deref().map(encoded);
            let after = after.map(|after| format!("&after_token={after}"));
            let path = format!("{first}{}", after.unwrap_or_default());
            let answer = self.ask(CHARGES, &path, None).await?;
            let rows = answer["results"]
                .as_array()
                .ok_or_else(|| unreadable(CHARGES.what, "it has no charges in it"))?;
            for row in rows {
                let read = read(row, day, begins, ends);
                lines.extend(read.map_err(|why| unreadable(CHARGES.what, &why))?);
            }
            let after = match &answer["next_token"] {
                Value::Null => return Ok(lines),
                Value::String(token) if token.is_empty() => return Ok(lines),
                Value::String(token) => Some(token.clone()),
                _ => return Err(unreadable(CHARGES.what, "nobody can tell if more follows")),
            };
            if after == next {
                return Err(unreadable(CHARGES.what, "the same page comes again"));
            }
            next = after;
        }
        Err(unreadable(CHARGES.what, "it never ends"))
    }
}

/// The lines of one charge: one for each of its parts, and one for what the parts do not add up to. Anything
/// that could be counted twice or not at all is refused, because a wrong sum looks like a right one.
fn read(row: &Value, day: Date, begins: Timestamp, ends: Timestamp) -> Result<Vec<Line>, String> {
    let is_outside =
        |at: Option<Timestamp>| at.is_some_and(|at| at < begins - OVER || at > ends + OVER);
    if is_outside(moment(&row["start"])) || is_outside(moment(&row["end"])) {
        return Err(format!("a charge of {day} reaches over that day"));
    }
    let whole = money::charge(&row["amount"]).ok_or("a charge has no amount above zero")?;
    let source = row["source"].as_str().unwrap_or_default();
    let line = |what: &str, part: Part, amount: Usd| Line {
        day,
        what: clean(what),
        kind: LineKind::Use,
        part,
        tag: None,
        amount,
        thing: source.rsplit_once('-').map(|(_, number)| number.to_owned()),
    };
    let mut lines = Vec::new();
    let mut sum = Usd::ZERO;
    let nothing = Vec::new();
    for item in row["items"].as_array().unwrap_or(&nothing) {
        let what = item["type"]
            .as_str()
            .ok_or("a part of a charge has no name")?;
        let amount = money::charge(&item["amount"]).ok_or("a part of a charge has no amount")?;
        sum = sum.checked_add(amount).ok_or("a charge is too large")?;
        let part = match what {
            // Its disk goes with the rental, so it is no disk that stands alone.
            "gpu" => Part::Of(Thing::Server),
            "disk" => Part::Of(Thing::Disk),
            "bwd" | "bwu" => Part::Traffic,
            _ => Part::Other,
        };
        lines.push(line(what, part, amount));
    }
    // Each part was rounded up by less than a millionth.
    let rounded = Usd::from_micros(lines.len() as u64);
    if sum.less(rounded) > whole {
        return Err("the parts of a charge are more than the whole".to_owned());
    }
    let rest = whole.less(sum);
    if rest > Usd::ZERO || lines.is_empty() {
        let what = row["type"].as_str().unwrap_or("charge");
        lines.push(line(what, Part::Other, rest));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(row: &Value) -> Result<Vec<Line>, String> {
        let day = Date::constant(2026, 1, 1);
        let (begins, ends) = bounds(day).expect("a day");
        read(row, day, begins, ends)
    }

    #[test]
    fn a_charge_is_told_apart_and_nothing_of_it_is_lost() {
        let row = json!({
            "source": "instance-77", "type": "instance", "amount": 1.0,
            "start": 1_767_225_600, "end": 1_767_300_000,
            "items": [{ "type": "gpu", "amount": 0.7 }, { "type": "disk", "amount": 0.1 },
                      { "type": "bwu", "amount": 0.1 }],
        });
        let all = lines(&row).expect("read");
        let sum: u64 = all.iter().map(|line| line.amount.micros()).sum();
        assert_eq!((all.len(), sum), (4, 1_000_000));
        assert!(all.iter().all(|line| line.thing.as_deref() == Some("77")));
        assert_eq!(all[2].part, Part::Traffic);
        assert_eq!(all[3].part, Part::Other);
    }

    #[test]
    fn a_charge_that_nobody_can_be_certain_of_is_refused() {
        for wrong in [
            json!({ "source": "instance-77" }),
            json!({ "amount": null }),
            json!({ "amount": "1" }),
            json!({ "amount": 1, "items": [{ "type": "gpu" }] }),
            json!({ "amount": 1, "items": [{ "type": "gpu", "amount": 2 }] }),
            json!({ "amount": 1, "start": 1_767_225_600, "end": 1_767_400_000 }),
        ] {
            assert!(lines(&wrong).is_err(), "{wrong}");
        }
    }
}
