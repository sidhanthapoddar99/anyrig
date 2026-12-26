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

/// What a server of this price costs from `from` to `to`.
pub fn cost_of(price: Usd, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
    price
        .per_hour_for(to.duration_since(from).max(LEAST))
        .ok_or_else(too_large)
}

/// The most that this server costs from `from` to `to`, with what it costs beside its hours. It is the one sum behind
/// what is set aside for a server and what a limit counts. A Spot server is in it at its price on demand, because its
/// own can rise up to that.
pub fn cost_with(server: &Server, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
    let beyond = server.beside.copied_beyond();
    whole(server, (server.price_per_hour, beyond), from, to)
}

/// The same at the price that it had at its start. A server shows this while it runs, and it is written down when it
/// is gone.
pub fn cost_so_far(server: &Server, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
    let beyond = server.beside.copied_so_far();
    whole(server, (server.hour_so_far(), beyond), from, to)
}

/// Nobody counts what a server did send, so all the traffic that money was set aside for counts as sent, and what its
/// copies into buckets sent counts where that is more.
fn whole(
    server: &Server,
    (hour, beyond): (Usd, Usd),
    from: Timestamp,
    to: Timestamp,
) -> Result<Usd, Refusal> {
    let hours = cost_of(hour, from, to)?;
    hours
        .max(server.beside.least.unwrap_or_default())
        .checked_add(server.beside.traffic.unwrap_or_default())
        .and_then(|sum| sum.checked_add(beyond))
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
            // What the saves of its jobs cost was known only after that was written down.
            let spent = reservation.and_then(|its| its.spent);
            let saves = server.beside.saves.most;
            let spent = spent.map(|spent| spent.checked_add(saves).ok_or_else(too_large));
            spent.transpose().ok()?.or(said)?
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
            cost_so_far(server, from, to).ok()?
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
        let most = cost_with(server, self.from, self.to).ok()?;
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
            // All of it, also when it took no time at all. At the edge of a month that is of the month that begins.
            return if moment > self.from {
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

    /// The same for a time that goes on with the clock, such as the last 24 hours. What ended when it begins is over.
    pub(crate) fn after(&self, from: Timestamp) -> Usd {
        if self.to > from {
            self.since(from)
        } else {
            Usd::ZERO
        }
    }

    /// Whether it took less than a second, which no count of seconds shows, and ended after `moment`, as
    /// [`Self::since`] counts it.
    pub(crate) fn is_a_moment_since(&self, moment: Timestamp) -> bool {
        self.to.duration_since(self.from) < SignedDuration::from_secs(1)
            && (self.to > moment || self.from >= moment)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// It counts for an hour, and that hour has to be in one month, or no cap knows of it.
    #[test]
    fn what_took_no_time_at_the_edge_of_a_month_counts_in_the_one_that_begins() {
        let at = |text: &str| text.parse::<Timestamp>().expect("a time");
        let edge = at("2026-12-01T00:00:00Z");
        let amount = Usd::from_micros(360_000);
        let cost = Cost::at(edge, amount);
        assert_eq!((cost.since(edge), cost.after(edge)), (amount, Usd::ZERO));
        assert!(cost.is_a_moment_since(edge));
        assert_eq!(cost.between(at("2026-11-01T00:00:00Z"), edge), Usd::ZERO);
        assert_eq!(cost.between(edge, at("2027-01-01T00:00:00Z")), amount);
        assert_eq!(cost.since(at("2026-12-01T00:00:01Z")), Usd::ZERO);
    }

    #[test]
    fn a_server_of_less_than_a_second_is_there_and_counts_once() {
        let at = |text: &str| text.parse::<Timestamp>().expect("a time");
        let cost = |from, to| Cost {
            amount: Usd::ZERO,
            from: at(from),
            to: at(to),
        };
        let month = at("2026-12-01T00:00:00Z");
        let short = cost("2026-12-24T00:00:00Z", "2026-12-24T00:00:00.6Z");
        assert!(short.is_a_moment_since(month));
        assert!(!short.is_a_moment_since(at("2026-12-25T00:00:00Z")));
        // Over the edge of a month it is one of the month that it ended in.
        let over = cost("2026-11-30T23:59:59.7Z", "2026-12-01T00:00:00.1Z");
        assert!(over.is_a_moment_since(month));
        let long = cost("2026-12-24T00:00:00Z", "2026-12-24T00:00:01Z");
        assert!(!long.is_a_moment_since(month));
    }
}
