//! How long servers waited in a pool, and what that cost.

use anyrig_caps::{Cost, Money, sum};
use anyrig_store::Starters;
use anyrig_types::{cause::Refusal, money::Usd, words};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

/// The time in which the servers of a row waited in a pool for somebody. It is a part of what they cost anyway.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Waiting {
    pub seconds: u64,
    pub cost: Usd,
    /// What those of them that wait now cost an hour.
    pub price_per_hour: Usd,
    /// Such as `12h 00m for $1.20, and $0.20/h now`.
    pub text: String,
}

#[derive(Default)]
pub(crate) struct Sum {
    seconds: u64,
    costs: Vec<Usd>,
    now: Vec<Usd>,
}

/// From when on a server belongs to somebody. Nothing while it still waits in its pool.
pub(crate) fn given(one: &Money<'_>, starters: &Starters) -> Option<Timestamp> {
    let Some(its) = starters.of(one.record) else {
        return Some(Timestamp::MIN);
    };
    if its.waits() {
        return None;
    }
    Some(its.given_at.unwrap_or(Timestamp::MIN))
}

impl Sum {
    pub(crate) fn add(
        &mut self,
        one: &Money<'_>,
        cost: Cost,
        given: Option<Timestamp>,
        (from, to): (Timestamp, Timestamp),
    ) {
        let until = given.map_or(to, |given| given.min(to));
        if until > from {
            self.seconds += cost.seconds_between(from, until);
            self.costs.push(cost.between(from, until));
        }
        if given.is_none() && one.record.is_open() {
            self.now.push(one.server.price_per_hour);
        }
    }

    pub(crate) fn told(self) -> Result<Option<Waiting>, Refusal> {
        let (cost, now) = (sum(self.costs.into_iter())?, sum(self.now.into_iter())?);
        if self.seconds == 0 && cost == Usd::ZERO && now == Usd::ZERO {
            return Ok(None);
        }
        let mut text = format!("{} for {}", words::hours(self.seconds), words::cost(cost));
        if now > Usd::ZERO {
            text += &format!(", and {} now", words::price(now));
        }
        Ok(Some(Waiting {
            seconds: self.seconds,
            cost,
            price_per_hour: now,
            text,
        }))
    }
}
