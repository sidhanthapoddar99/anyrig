//! What the servers cost, spread over the days they ran.

use anyrig_caps::{Cost, Hidden, KeptMoney, Stated, month_start, sum};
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

/// The share with this name, and a new one when there is none yet.
fn share_of(all: &mut Vec<Share>, name: String) -> &mut Share {
    let at = all.iter().position(|share| share.name == name);
    let at = at.unwrap_or_else(|| {
        all.push(Share {
            name,
            servers: 0,
            seconds: 0,
            cost: Usd::ZERO,
        });
        all.len() - 1
    });
    &mut all[at]
}

/// `costs` holds each server with what it cost, or nothing when that cannot be told. `stated` is what people
/// said about those that cannot be read.
pub(crate) fn add_up(
    costs: &[(ServerView, Option<Cost>)],
    stated: &[Stated<'_>],
    kept: &[KeptMoney<'_>],
    calendar: &Calendar,
    hidden: &[Hidden<'_>],
) -> Result<Spending, Refusal> {
    let known = || {
        costs
            .iter()
            .filter_map(|(server, cost)| Some((server, cost.as_ref()?)))
    };
    let kept_between = |from, to| {
        let all = kept.iter().map(|one| one.between(from, to));
        sum(all.collect::<Result<Vec<_>, _>>()?.into_iter())
    };
    // What is kept costs money like a server, so every sum of a time holds both.
    let all_between = |from, to| {
        let said = stated.iter().map(|one| &one.cost);
        let servers = known().map(|(_, cost)| cost).chain(said);
        let servers = servers.map(|cost| cost.between(from, to));
        sum(servers.chain([kept_between(from, to)?]))
    };
    let days = calendar
        .days
        .windows(2)
        .map(|edges| {
            let (from, to) = (edges[0].timestamp(), edges[1].timestamp());
            Ok(Day {
                date: edges[0].date().to_string(),
                cost: all_between(from, to)?,
            })
        })
        .collect::<Result<_, Refusal>>()?;
    let shares = |name: fn(&ServerView) -> String,
                  whose: fn(&Stated<'_>) -> String,
                  kept_name: fn(&KeptMoney<'_>) -> String|
     -> Result<Vec<Share>, Refusal> {
        let mut out: Vec<Share> = Vec::new();
        let said = stated.iter().map(|one| (whose(one), &one.cost));
        for (name, cost) in known()
            .map(|(server, cost)| (name(server), cost))
            .chain(said)
        {
            let (amount, seconds) = (
                cost.between(calendar.month, calendar.end),
                cost.seconds_between(calendar.month, calendar.end),
            );
            if amount == Usd::ZERO && seconds == 0 {
                continue;
            }
            let share = share_of(&mut out, name);
            share.servers += 1;
            share.seconds += seconds;
            share.cost = sum([share.cost, amount].into_iter())?;
        }
        for one in kept {
            let amount = one.between(calendar.month, calendar.end)?;
            if amount != Usd::ZERO {
                let share = share_of(&mut out, kept_name(one));
                share.cost = sum([share.cost, amount].into_iter())?;
            }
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
        today: all_between(calendar.today, calendar.end)?,
        month: all_between(calendar.month, calendar.end)?,
        kept_month: kept_between(calendar.month, calendar.end)?,
        kept_per_month: sum(kept.iter().map(|one| one.per_month))?,
        kept_at_least: false,
        per_hour: sum(costs
            .iter()
            .filter(|(server, _)| server.open)
            .map(|(server, _)| server.price_per_hour))?,
        still_reserved: sum(costs.iter().filter_map(|(server, _)| server.still_reserved))?,
        days,
        by_account: shares(
            |server| {
                let named = server.account.clone();
                named.unwrap_or_else(|| format!("{} {}", server.provider, server.profile))
            },
            |one| {
                let named = one.account.map(ToOwned::to_owned);
                named.unwrap_or_else(|| format!("{} {}", one.at.provider, one.at.profile))
            },
            |one| {
                let its = &one.record.account;
                let named = one.account.map(ToOwned::to_owned);
                named.unwrap_or_else(|| format!("{} {}", its.provider, its.profile))
            },
        )?,
        by_project: shares(
            |server| server.project.clone().unwrap_or_default(),
            |_| String::new(),
            |one| one.record.project.clone().unwrap_or_default(),
        )?,
        at_least: hidden.iter().any(|one| one.is_unknown(calendar.oldest))
            || costs.iter().any(|(server, cost)| {
                cost.is_none() && server.gone_at.is_none_or(|gone| gone >= calendar.oldest)
            }),
        open_at_least: costs
            .iter()
            .any(|(server, _)| server.open && server.still_reserved.is_none()),
    })
}
