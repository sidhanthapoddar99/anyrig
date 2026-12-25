//! What one server cost, spread over the time it ran.

use anyrig_types::{
    cause::Refusal,
    money::Usd,
    record::{Record, Reservation},
    server::{Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};

use crate::too_large;

/// A server counts for an hour at least, however short it ran. Some providers bill a begun hour whole, and
/// what is set aside must never be less than what is written down in the end.
pub(crate) const LEAST: SignedDuration = SignedDuration::from_hours(1);

/// What a server of this price costs from `from` to `to`. It is the one sum behind what is set aside for a
/// server, what it shows while it runs, and what is written down when it is gone.
pub fn cost_of(price: Usd, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
    price
        .per_hour_for(to.duration_since(from).max(LEAST))
        .ok_or_else(too_large)
}

/// What one server cost, and the time it cost that in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub amount: Usd,
    from: Timestamp,
    to: Timestamp,
}

impl Cost {
    /// Nothing when it cannot be told. A server that may still bill costs until now, also past its own end,
    /// because the provider has not said that it is gone.
    pub(crate) fn of(
        record: &Record,
        server: &Server,
        reservation: Option<&Reservation>,
        said: Option<Usd>,
        now: Timestamp,
    ) -> Option<Self> {
        let from = server.started_at.unwrap_or(record.created_at);
        let to = server.gone_at.unwrap_or(now).max(from);
        let amount = if server.state == ServerState::Gone {
            reservation.and_then(|its| its.spent).or(said)?
        } else if server.started_at.is_none() {
            // The provider may have been asked. What it started, and when, is not known. A start that is
            // still at work has cost nothing worth counting.
            let is_starting = server.state == ServerState::Wanted && !record.is_late(now);
            return is_starting.then_some(Self {
                amount: Usd::ZERO,
                from,
                to: from,
            });
        } else {
            cost_of(server.hour_so_far(), from, to).ok()?
        };
        Some(Self { amount, from, to })
    }

    /// All of it at one moment, when nobody knows how long the server ran.
    pub(crate) const fn at(moment: Timestamp, amount: Usd) -> Self {
        Self {
            amount,
            from: moment,
            to: moment,
        }
    }

    /// The same as it counts against a cap. Nobody tells anyrig that the price of a spot server rose since its
    /// start, so one that is gone goes on counting with its price on demand, which it never passes. While it is
    /// open, what is set aside beside its cost already holds that.
    pub(crate) fn counted(self, server: &Server) -> Option<Self> {
        let is_known = server.taking.now_per_hour.is_none()
            || server.started_at.is_none()
            || server.state != ServerState::Gone;
        if is_known {
            return Some(self);
        }
        let most = cost_of(server.price_per_hour, self.from, self.to).ok()?;
        Some(Self {
            amount: self.amount.max(most),
            ..self
        })
    }

    /// The part of it that fell before `moment`.
    fn before(&self, moment: Timestamp) -> Usd {
        let all = nanos(self.to.duration_since(self.from));
        let part = nanos(moment.duration_since(self.from));
        if part >= all {
            // All of it, also when it took no time at all.
            return if moment > self.from || (all == 0 && moment >= self.from) {
                self.amount
            } else {
                Usd::ZERO
            };
        }
        let micros = u128::from(self.amount.micros()) * part / all;
        Usd::from_micros(u64::try_from(micros).unwrap_or(u64::MAX))
    }

    /// Parts next to each other add up to the whole, because each is the difference of two such sums.
    pub fn between(&self, from: Timestamp, to: Timestamp) -> Usd {
        self.before(to).less(self.before(from))
    }

    /// All of it from then on. A clock that was set back can leave a cost in the future, and it counts too.
    pub fn since(&self, from: Timestamp) -> Usd {
        self.between(from, Timestamp::MAX)
    }

    /// Whether it took less than a second, which [`Self::seconds_between`] does not count, and ended after `moment`.
    pub(crate) fn is_a_moment_since(&self, moment: Timestamp) -> bool {
        self.to.duration_since(self.from) < SignedDuration::from_secs(1) && self.to > moment
    }

    pub fn seconds_between(&self, from: Timestamp, to: Timestamp) -> u64 {
        let time = self
            .to
            .min(to)
            .duration_since(self.from.max(from))
            .as_secs();
        u64::try_from(time).unwrap_or(0)
    }
}

/// A negative time counts as none.
fn nanos(time: SignedDuration) -> u128 {
    u128::try_from(time.as_nanos()).unwrap_or(0)
}
