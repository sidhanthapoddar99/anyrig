//! What the account has left, and what its deployments cost.
//!
//! The network keeps one sum for each deployment: what went to its provider until its last settlement. A lease
//! costs the same for each block, so that sum is laid over the days by time. The days together always make
//! exactly the sum.

use anyrig_provider_contract::{Amount, Balance, Bill, Failure, Line, LineKind, Part, Tags, Thing};
use anyrig_types::money::Usd;
use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};

use crate::{
    console::{call::Caller, refused::unreadable},
    money::paid,
    offer::blocks::Pace,
    seen::deployment::{ACTIVE, CLOSED, Deployment},
};

/// No block came faster than this. With it a deployment that ended long before the bill is left out without a
/// question for each of its blocks.
const FASTEST_BLOCK: SignedDuration = SignedDuration::from_secs(5);

/// A deployment's cost and the time that it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cost {
    from: Timestamp,
    until: Timestamp,
    all: Usd,
}

impl Cost {
    /// What was spent until this moment.
    fn by(&self, moment: Timestamp) -> u64 {
        let millis = |time: SignedDuration| u128::try_from(time.as_millis()).unwrap_or(0);
        let whole = millis(self.until.duration_since(self.from));
        let gone = millis(moment.duration_since(self.from));
        let all = u128::from(self.all.micros());
        if whole == 0 {
            return if moment > self.from {
                self.all.micros()
            } else {
                0
            };
        }
        // It is never more than `all`, which fits.
        u64::try_from(all * gone.min(whole) / whole).unwrap_or(self.all.micros())
    }

    fn between(&self, from: Timestamp, until: Timestamp) -> Usd {
        Usd::from_micros(self.by(until).saturating_sub(self.by(from)))
    }
}

fn start_of(day: Date) -> Result<Timestamp, Failure> {
    let start = day.to_zoned_datetime(TimeZone::UTC);
    start
        .map(|start| start.timestamp())
        .map_err(|why| unreadable("a day of the bill", why))
}

impl Caller {
    pub(crate) async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        let (wallet, tops_up, open) = tokio::try_join!(
            self.wallet(),
            self.tops_up_by_itself(),
            self.list(ACTIVE, None),
        )?;
        let as_of = self.clock.now();
        let balance = |id: &str, name: &str, left, only_for, per_hour| Balance {
            id: id.to_owned(),
            name: name.to_owned(),
            left,
            first: None,
            only_for,
            per_hour,
            expires: None,
            as_of,
        };
        // The balance is no limit any more once the card is charged by itself, so its name says that.
        let name = if tops_up {
            "Console credits (Auto Top-Up is on, so the card is charged by itself)"
        } else {
            "Console credits"
        };
        let free = Amount::Usd(wallet.free()?);
        let mut all = vec![balance("credits", name, free, Vec::new(), per_hour(&open))];
        let (held, whose) = wallet.held()?;
        if held > Usd::ZERO {
            let name = "Held for what runs, and given back when it closes";
            all.push(balance("escrow", name, Amount::Usd(held), whose, None));
        }
        for (coin, amount) in wallet.not_counted()? {
            let thousandths = amount
                .thousandths()
                .ok_or_else(|| unreadable("an amount", "it is too large"))?;
            let units = Amount::Units {
                name: coin.clone(),
                thousandths,
                worth: None,
            };
            all.push(balance(
                &coin,
                "Another coin, not counted",
                units,
                Vec::new(),
                None,
            ));
        }
        Ok(all)
    }

    pub(crate) async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        let (first, last) = (start_of(from)?, start_of(until)?);
        let (open, closed, pace) = tokio::try_join!(
            self.list(ACTIVE, None),
            self.list(CLOSED, None),
            self.pace(),
        )?;
        let as_of = self.clock.now();
        let mut lines = Vec::new();
        // The closed ones come out of what the Console has read in, which is certain only until then.
        let mut counted_until = pace.last.1;
        for one in &open {
            let cost = self.cost(one, &pace).await?;
            counted_until = counted_until.min(cost.until);
            add(&mut lines, one, cost, (first, last))?;
        }
        for one in &closed {
            // One that closed between the two lists stands in both, and the later answer has all of it.
            let id = Some(one.id()?.to_string());
            lines.retain(|line: &Line| line.thing != id);
            if !ended_before(one, &pace, first)? {
                let cost = self.cost(one, &pace).await?;
                add(&mut lines, one, cost, (first, last))?;
            }
        }
        Ok(Bill {
            lines,
            // The open ones are read from the network and the closed ones from what the Console has read in. One
            // that closed a moment ago is in neither, with all its days, and no answer of the Console shows that.
            // So a cost can always still come, and no bill is ever called final.
            is_final: false,
            tags: Tags::Seen,
            counted_until: Some(counted_until),
            as_of,
        })
    }

    async fn cost(&self, one: &Deployment, pace: &Pace) -> Result<Cost, Failure> {
        let state = &one.escrow_account.state;
        Ok(Cost {
            from: self.time_of(one.created_at(), pace).await?,
            until: self.time_of(&state.settled_at, pace).await?,
            all: paid(&state.transferred)?,
        })
    }

    async fn time_of(&self, height: &str, pace: &Pace) -> Result<Timestamp, Failure> {
        let height = number(height)?;
        match self.block(height).await? {
            Some(time) => Ok(time),
            // The newest blocks are not known yet, and they are from right now.
            None if height > pace.last.0 => Ok(self.clock.now()),
            None => Err(unreadable(
                "a block",
                format!("it has no time for block {height}"),
            )),
        }
    }
}

/// What goes off the credits in an hour. Nothing when one price cannot be read, because the sum of the others
/// would be too low.
fn per_hour(open: &[Deployment]) -> Option<Amount> {
    let live = open
        .iter()
        .flat_map(|one| &one.leases)
        .filter(|lease| lease.is_live());
    let all = live.map(|lease| lease.per_hour().ok());
    let all = all.reduce(|sum, price| sum?.checked_add(price?));
    all.unwrap_or(Some(Usd::ZERO)).map(Amount::Usd)
}

fn number(height: &str) -> Result<u64, Failure> {
    height
        .parse()
        .map_err(|_| unreadable("a block", format!("{height:?} is no number of one")))
}

fn ended_before(one: &Deployment, pace: &Pace, first: Timestamp) -> Result<bool, Failure> {
    let settled = number(&one.escrow_account.state.settled_at)?;
    // Later than the last block that was measured with, so nobody can say it yet.
    let Some(blocks) = pace.last.0.checked_sub(settled) else {
        return Ok(false);
    };
    let blocks = i64::try_from(blocks).unwrap_or(0);
    let latest = FASTEST_BLOCK
        .as_secs()
        .checked_mul(blocks)
        .and_then(|seconds| {
            pace.last
                .1
                .checked_sub(SignedDuration::from_secs(seconds))
                .ok()
        });
    Ok(latest.is_some_and(|latest| latest < first))
}

/// One line for each day of the bill on which it cost something.
fn add(
    lines: &mut Vec<Line>,
    one: &Deployment,
    cost: Cost,
    (first, last): (Timestamp, Timestamp),
) -> Result<(), Failure> {
    let tag = one.mark()?.map(|mark| mark.tag);
    let thing = one.id()?.to_string();
    let mut day = cost.from.max(first).to_zoned_datetime(TimeZone::UTC).date();
    loop {
        let next = day
            .tomorrow()
            .map_err(|why| unreadable("a day of the bill", why))?;
        let (from, until) = (start_of(day)?, start_of(next)?);
        if from >= last || from > cost.until {
            return Ok(());
        }
        let amount = cost.between(from, until);
        if amount > Usd::ZERO {
            lines.push(Line {
                day,
                what: "lease".to_owned(),
                kind: LineKind::Use,
                part: Part::Of(Thing::Server),
                tag: tag.clone(),
                amount,
                thing: Some(thing.clone()),
            });
        }
        day = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a time")
    }

    #[test]
    fn the_days_together_make_exactly_what_was_paid() {
        let cost = Cost {
            from: at("2026-12-24T21:00:00Z"),
            until: at("2026-12-26T04:00:00Z"),
            all: Usd::from_micros(1_000_003),
        };
        let days = [
            ("2026-12-24T00:00:00Z", "2026-12-25T00:00:00Z"),
            ("2026-12-25T00:00:00Z", "2026-12-26T00:00:00Z"),
            ("2026-12-26T00:00:00Z", "2026-12-27T00:00:00Z"),
        ];
        let sum: u64 = days
            .iter()
            .map(|(from, until)| cost.between(at(from), at(until)).micros())
            .sum();
        assert_eq!(sum, 1_000_003);
        let moment = Cost {
            until: cost.from,
            ..cost
        };
        assert_eq!(moment.between(at(days[0].0), at(days[0].1)), cost.all);
        assert_eq!(moment.between(at(days[1].0), at(days[1].1)), Usd::ZERO);
    }
}
