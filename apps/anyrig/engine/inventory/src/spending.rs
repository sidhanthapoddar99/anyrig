//! What the servers cost, spread over the days they ran.

use anyrig_caps::{Cost, may_count, month_start, sum};
use anyrig_store::Damaged;
use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{Timestamp, ToSpan, ZonedDateTime, tz::TimeZone};

use crate::view::{Day, ServerView, Share, Spending};

const DAYS: i64 = 30;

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
        let month = month_start(now, &zone)?;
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
            oldest: first.min(month),
            zone,
            days,
            today: today.timestamp(),
            month,
            end,
        })
    }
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
        still_reserved: sum(costs.iter().filter_map(|(server, _)| server.still_reserved))?,
        days,
        by_account: shares(|server| {
            server
                .account
                .clone()
                .unwrap_or_else(|| format!("{} {}", server.provider, server.profile))
        })?,
        by_project: shares(|server| server.project.clone().unwrap_or_default())?,
        at_least: damaged.iter().any(|one| may_count(one, calendar.oldest))
            || costs.iter().any(|(server, cost)| {
                cost.is_none() && server.gone_at.is_none_or(|gone| gone >= calendar.oldest)
            }),
        open_at_least: damaged.iter().any(|one| one.open && one.may_hold_a_cost())
            || costs
                .iter()
                .any(|(server, _)| server.open && server.still_reserved.is_none()),
    })
}
