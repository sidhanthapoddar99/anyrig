//! What the servers cost, spread over the days they ran.

use anyrig_store::Damaged;
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    record::{Record, Reservation},
    server::{Server, ServerState},
};
use jiff::{SignedDuration, Timestamp, ToSpan, ZonedDateTime, tz::TimeZone};

use crate::{
    damaged::hides_a_cost,
    limits::still_reserved,
    problems::is_late,
    view::{Day, ServerView, Share, Spending},
};

const DAYS: i64 = 30;

/// What one server cost, and the time it cost that in.
pub(crate) struct Cost {
    pub(crate) amount: Usd,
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
        now: Timestamp,
    ) -> Option<Self> {
        let from = server.started_at.unwrap_or(record.created_at);
        let to = server.gone_at.unwrap_or(now).max(from);
        let amount = if server.state == ServerState::Gone {
            reservation?.spent?
        } else if server.started_at.is_none() {
            // The provider may have been asked. What it started, and when, is not known. A start that is
            // still at work has cost nothing worth counting.
            let is_starting = server.state == ServerState::Wanted && !is_late(record, now);
            return is_starting.then_some(Self {
                amount: Usd::ZERO,
                from,
                to: from,
            });
        } else {
            server
                .price_per_hour
                .per_hour_for(to.duration_since(from))?
        };
        Some(Self { amount, from, to })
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
    pub(crate) fn between(&self, from: Timestamp, to: Timestamp) -> Usd {
        Usd::from_micros(
            self.before(to)
                .micros()
                .saturating_sub(self.before(from).micros()),
        )
    }

    /// All of it from then on. A clock that was set back can leave a cost in the future, and it counts too.
    pub(crate) fn since(&self, from: Timestamp) -> Usd {
        self.between(from, Timestamp::MAX)
    }

    fn seconds_between(&self, from: Timestamp, to: Timestamp) -> u64 {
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

/// The edges of today and of this month in one time zone.
pub(crate) struct Calendar {
    zone: TimeZone,
    /// The starts of the last days, today's last, and then the start of tomorrow.
    days: Vec<ZonedDateTime>,
    pub(crate) today: Timestamp,
    pub(crate) month: Timestamp,
    pub(crate) end: Timestamp,
    /// The earliest moment that any of these sums counts from.
    pub(crate) oldest: Timestamp,
}

impl Calendar {
    pub(crate) fn at(now: Timestamp, zone: TimeZone) -> Result<Self, Refusal> {
        let wrong = |e: jiff::Error| Refusal::internal(format!("A day could not be counted: {e}"));
        let today = now
            .to_zoned_datetime(zone.clone())
            .start_of_day()
            .map_err(wrong)?;
        let month = today
            .first_of_month()
            .and_then(|day| day.start_of_day())
            .map_err(wrong)?;
        let days = (1 - DAYS..=1)
            .map(|step| {
                today
                    .checked_add(step.days())
                    .and_then(|day| day.start_of_day())
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(wrong)?;
        let end = days.last().map_or(now, ZonedDateTime::timestamp);
        let first = days.first().map_or(now, ZonedDateTime::timestamp);
        Ok(Self {
            oldest: first.min(month.timestamp()),
            zone,
            days,
            today: today.timestamp(),
            month: month.timestamp(),
            end,
        })
    }
}

/// Adds up. A sum that does not fit is an error, because a smaller one would slip under a cap.
pub(crate) fn sum(amounts: impl Iterator<Item = Usd>) -> Result<Usd, Refusal> {
    let mut all = Usd::ZERO;
    for amount in amounts {
        all = all
            .checked_add(amount)
            .ok_or_else(|| Refusal::internal("A cost is too large to count"))?;
    }
    Ok(all)
}

/// `costs` holds each server with what it cost, or nothing when that cannot be told.
pub(crate) fn add_up(
    costs: &[(ServerView, Option<Cost>)],
    calendar: &Calendar,
    damaged: &[Damaged],
) -> Result<Spending, Refusal> {
    let known = || {
        costs
            .iter()
            .filter_map(|(server, cost)| Some((server, cost.as_ref()?)))
    };
    let days = calendar
        .days
        .windows(2)
        .map(|edges| {
            let (from, to) = (edges[0].timestamp(), edges[1].timestamp());
            Ok(Day {
                date: edges[0].date().to_string(),
                cost: sum(known().map(|(_, cost)| cost.between(from, to)))?,
            })
        })
        .collect::<Result<_, Refusal>>()?;
    let shares = |name: fn(&ServerView) -> String| -> Result<Vec<Share>, Refusal> {
        let mut out: Vec<Share> = Vec::new();
        for (server, cost) in known() {
            let (amount, seconds) = (
                cost.between(calendar.month, calendar.end),
                cost.seconds_between(calendar.month, calendar.end),
            );
            if amount == Usd::ZERO && seconds == 0 {
                continue;
            }
            let name = name(server);
            let at = out
                .iter()
                .position(|share| share.name == name)
                .unwrap_or_else(|| {
                    out.push(Share {
                        name,
                        servers: 0,
                        seconds: 0,
                        cost: Usd::ZERO,
                    });
                    out.len() - 1
                });
            let share = &mut out[at];
            share.servers += 1;
            share.seconds += seconds;
            share.cost = sum([share.cost, amount].into_iter())?;
        }
        out.sort_by(|a, b| b.cost.cmp(&a.cost).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    };
    Ok(Spending {
        zone: calendar
            .zone
            .iana_name()
            .unwrap_or("this computer's time")
            .to_owned(),
        today: sum(known().map(|(_, cost)| cost.between(calendar.today, calendar.end)))?,
        month: sum(known().map(|(_, cost)| cost.between(calendar.month, calendar.end)))?,
        per_hour: sum(costs
            .iter()
            .filter(|(server, _)| server.open)
            .map(|(server, _)| server.price_per_hour))?,
        still_reserved: still_reserved(costs.iter())?,
        days,
        by_account: shares(|server| {
            server
                .account
                .clone()
                .unwrap_or_else(|| format!("{} {}", server.provider, server.profile))
        })?,
        by_project: shares(|server| server.project.clone().unwrap_or_default())?,
        at_least: hides_a_cost(damaged, calendar.oldest)
            || costs.iter().any(|(server, cost)| {
                cost.is_none() && server.gone_at.is_none_or(|gone| gone >= calendar.oldest)
            }),
        open_at_least: damaged.iter().any(|one| one.open && one.may_hold_a_cost())
            || costs
                .iter()
                .any(|(server, _)| server.open && server.still_reserved.is_none()),
    })
}
