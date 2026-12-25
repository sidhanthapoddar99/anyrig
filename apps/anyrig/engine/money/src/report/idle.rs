//! How long servers did nothing in some time, and what that cost. The crate that sees them says what it saw of
//! each hour. Here it is only cut to the time of a row and added up.

use std::collections::BTreeMap;

use anyrig_caps::{Cost, Money, sum};
use anyrig_types::{cause::Refusal, id::RecordId, look::HourUse, money::Usd, words};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use super::UnitsUsed;

/// What was seen of each server, hour by hour and first to last. An hour that nobody saw is not in it, and neither
/// is a server of which nobody saw anything.
pub type HoursSeen = BTreeMap<RecordId, Vec<HourUse>>;

const HOUR: SignedDuration = SignedDuration::from_hours(1);
/// Each hour is kept in whole seconds, so a sum over many of them misses a few that somebody did see.
const ROUNDED: u64 = 60;

/// The time in which the servers of a row did nothing. It is a part of what they cost anyway, and never beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Idle {
    pub seconds: u64,
    /// True when nobody saw some of the time that they ran. That time is neither idle nor busy, so everything here
    /// is only the least it can be.
    pub at_least: bool,
    /// What it cost on the servers that are paid in dollars. Nothing when all of them are paid in units.
    pub cost: Option<Usd>,
    /// What it used of units that are no dollars.
    pub units: Vec<UnitsUsed>,
    /// Such as `at least 212h 10m`.
    pub time_words: String,
    /// Such as `at least $3.00 and 12.5 compute units`. Dollars that come from units never stand in it.
    pub cost_words: String,
    /// All of it in dollars, also what is paid in units. It is only to sort by, and no screen shows it, because these
    /// dollars never stand anywhere without their rate.
    #[serde(skip)]
    pub worth: Usd,
}

/// Adds up the servers of one row.
#[derive(Default)]
pub(crate) struct Sum<'a> {
    servers: usize,
    seconds: u64,
    /// All that somebody saw, idle or not, and all that nobody saw.
    seen: u64,
    unseen: u64,
    /// A server may be missing, or nobody knows when it ran.
    misses: bool,
    dollars: Vec<Usd>,
    worth: Vec<Usd>,
    units: BTreeMap<&'a str, u64>,
}

impl<'a> Sum<'a> {
    /// Nobody knows how long this one ran.
    pub(crate) fn miss(&mut self) {
        self.misses = true;
    }

    pub(crate) fn add(
        &mut self,
        one: &Money<'a>,
        cost: Cost,
        hours: &[HourUse],
        (from, to): (Timestamp, Timestamp),
    ) {
        self.servers += 1;
        let (seconds, seen) = within(hours, &cost, from, to);
        let unseen = cost.seconds_between(from, to).saturating_sub(seen);
        self.seconds = self.seconds.saturating_add(seconds);
        self.seen = self.seen.saturating_add(seen);
        self.unseen = self.unseen.saturating_add(unseen);
        let time = SignedDuration::from_secs(i64::try_from(seconds).unwrap_or(i64::MAX));
        // Never more than all that it cost in this time.
        let all = cost.between(from, to);
        let its = one.server.price_per_hour.per_hour_for(time);
        let its = its.unwrap_or(all).min(all);
        self.worth.push(its);
        let Some(own) = &one.server.own_price else {
            self.dollars.push(its);
            return;
        };
        let used = self.units.entry(own.unit.as_str()).or_default();
        match own.for_time(time) {
            Some(more) => *used = used.saturating_add(more),
            None => self.misses = true,
        }
    }

    /// Nothing when nobody can tell any of it, which is not the same as 0.
    pub(crate) fn told(self) -> Result<Option<Idle>, Refusal> {
        let at_least = self.misses || self.unseen > ROUNDED;
        // Also one that began a moment ago, because a zero would say that somebody had looked.
        let nobody_looked = self.servers > 0 && self.seen == 0;
        if self.seconds == 0 && (at_least || nobody_looked) {
            return Ok(None);
        }
        let cost = if self.dollars.is_empty() && !self.units.is_empty() {
            None
        } else {
            Some(sum(self.dollars.into_iter())?)
        };
        let units = self.units.into_iter();
        // One that did something all the time says nothing here.
        let units = units.filter(|(_, used)| *used > 0 || cost.is_none());
        let units: Vec<_> = units
            .map(|(unit, used)| UnitsUsed::of(unit, used, false))
            .collect();
        let dollars = cost.filter(|its| *its > Usd::ZERO || units.is_empty());
        let parts = dollars.map(words::cost).into_iter();
        let parts: Vec<_> = parts
            .chain(units.iter().map(|its| its.text.clone()))
            .collect();
        let least = if at_least { "at least " } else { "" };
        Ok(Some(Idle {
            seconds: self.seconds,
            at_least,
            cost,
            units,
            time_words: format!("{least}{}", words::hours(self.seconds)),
            cost_words: format!("{least}{}", parts.join(" and ")),
            worth: sum(self.worth.into_iter())?,
        }))
    }
}

/// The seconds of this time in which the server did nothing for certain, and all of which somebody can say whether it did.
///
/// An hour is one sum, and nobody knows where in it the idle part lay. So when the edge of a day cuts one, only what
/// cannot lie on the other side of that edge counts.
fn within(hours: &[HourUse], cost: &Cost, from: Timestamp, to: Timestamp) -> (u64, u64) {
    let (mut idle, mut told) = (0, 0);
    for one in hours {
        let end = one.hour.checked_add(HOUR).unwrap_or(Timestamp::MAX);
        let here = cost.seconds_between(from.max(one.hour), to.min(end));
        let elsewhere = cost.seconds_between(one.hour, end).saturating_sub(here);
        let surely = |seconds: u32| u64::from(seconds).saturating_sub(elsewhere).min(here);
        let quiet = surely(one.idle_seconds);
        idle += quiet;
        let awake = surely(one.seconds_seen.saturating_sub(one.idle_seconds));
        told += (quiet + awake).min(here);
    }
    (idle, told)
}
