//! How much of each cap is taken.

use anyrig_config::Config;
use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{SignedDuration, Timestamp};

use crate::{
    spending::{Calendar, Cost, sum},
    view::{Limit, ServerView, Span},
};

type Costs = [(ServerView, Option<Cost>)];

/// A day of a cap is the last 24 hours and no calendar day. With a new start at midnight, somebody could
/// spend two days' money within ten minutes.
const DAY: SignedDuration = SignedDuration::from_hours(24);

/// Two rows for all accounts together, then two for each account, also where no cap is set. `damaged` says
/// that an open record cannot be read: it may belong to any account.
pub(crate) fn limits(
    costs: &Costs,
    calendar: &Calendar,
    config: &Config,
    now: Timestamp,
    damaged: bool,
) -> Result<Vec<Limit>, Refusal> {
    let caps = &config.caps;
    let accounts = config
        .accounts
        .iter()
        .map(|(name, account)| (Some(name), account.day, account.month));
    let mut out = Vec::new();
    for (account, day, month) in std::iter::once((None, caps.day, caps.month)).chain(accounts) {
        for (span, from, cap) in [
            (Span::Day, now - DAY, day),
            (Span::Month, calendar.month, month),
        ] {
            let its = || {
                costs
                    .iter()
                    .filter(|(server, _)| account.is_none() || server.account.as_ref() == account)
            };
            let used = sum(its()
                .filter_map(|(_, cost)| cost.as_ref())
                .map(|cost| cost.between(from, calendar.end)))?;
            let reserved = still_reserved(its())?;
            let at_least = damaged
                || its().any(|(server, cost)| {
                    cost.is_none() && server.gone_at.is_none_or(|gone| gone >= from)
                });
            let left = cap.filter(|_| !at_least).map(|cap| {
                let taken = used.micros().saturating_add(reserved.micros());
                Usd::from_micros(cap.micros().saturating_sub(taken))
            });
            out.push(Limit {
                account: account.cloned(),
                span,
                cap,
                used,
                reserved,
                left,
                at_least,
            });
        }
    }
    Ok(out)
}

/// What is set aside for the open ones of these servers and not spent yet. It counts whole, also the part
/// that falls after the month, because a start has to find room for all of it.
pub(crate) fn still_reserved<'a>(
    servers: impl Iterator<Item = &'a (ServerView, Option<Cost>)>,
) -> Result<Usd, Refusal> {
    sum(servers
        .filter(|(server, _)| server.open)
        .filter_map(|(server, cost)| {
            let spent = cost.as_ref().map_or(0, |cost| cost.amount.micros());
            let reserved = server.most_it_can_cost?.micros();
            Some(Usd::from_micros(reserved.saturating_sub(spent)))
        }))
}
