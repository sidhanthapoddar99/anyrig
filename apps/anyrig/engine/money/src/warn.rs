//! What a person should hear in time: a credit that expires, and a balance that runs out before its servers
//! end. It works from what is kept and from the clock and asks nobody, so it also speaks without a network.

use anyrig_caps::Book;
use anyrig_inventory::{Seen, view::Notice};
use anyrig_types::{cause::Refusal, words::span};
use jiff::{SignedDuration, Timestamp};

use crate::{
    credits::{self, CreditState, Known},
    grants::Lot,
};

/// The time that says how fast an account uses its credit.
pub(crate) const PACE_OVER: SignedDuration = SignedDuration::from_hours(30 * 24);
/// A number older than this is shown with its age.
const OLD: SignedDuration = SignedDuration::from_hours(24);
/// The page with everything about it.
const PAGE: &str = "spending/credits";

/// What an account used in [`PACE_OVER`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    pub(crate) used: u64,
}

impl Pace {
    fn over(self, time: SignedDuration) -> u64 {
        let seconds = u128::try_from(time.as_secs()).unwrap_or(0);
        let all = u128::try_from(PACE_OVER.as_secs()).unwrap_or(1);
        u64::try_from(u128::from(self.used) * seconds / all).unwrap_or(u64::MAX)
    }
}

/// One part of the credit with this number, and what of it is lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    of: usize,
    at: Timestamp,
    left: u64,
    lost: u64,
}

/// What of each part is lost when the account goes on at this pace. The part that expires first is used first,
/// whichever credit it belongs to, because all of them pay for the same servers.
fn lost(lots: &[(usize, Lot)], pace: Pace, now: Timestamp) -> Vec<Part> {
    let mut dated: Vec<_> = lots
        .iter()
        .filter_map(|(of, lot)| Some((lot.expires.filter(|at| *at > now)?, lot.left, *of)))
        .collect();
    dated.sort_unstable();
    let mut taken = 0_u64;
    dated
        .into_iter()
        .map(|(at, left, of)| {
            let used = pace.over(at.duration_since(now)).saturating_sub(taken);
            let part = used.min(left);
            taken = taken.saturating_add(part);
            let lost = left - part;
            Part { of, at, left, lost }
        })
        .collect()
}

/// One thing to say about a credit.
pub(crate) struct Warning {
    /// The same for as long as it is about the same credit and the same date.
    pub(crate) id: String,
    pub(crate) text: String,
}

/// Everything there is to say about the credits of one account.
pub(crate) fn sentences(
    desk: crate::Desk<'_>,
    book: &Book<'_>,
    name: &str,
    known: &[Known],
) -> Vec<Warning> {
    let mut out = Vec::new();
    let most = SignedDuration::from_hours(i64::from(desk.config.credits.warn_days) * 24);
    let live = known.iter();
    let live: Vec<_> = live
        .filter(|one| one.view.state == CreditState::Live)
        .collect();
    for (number, one) in live.iter().enumerate() {
        let view = &one.view;
        let old = one
            .read_at
            .map(|at| desk.now.duration_since(at))
            .filter(|age| *age > OLD && view.source == credits::Source::Provider)
            .map_or_else(String::new, |age| {
                format!(" This was read {} ago.", span(age))
            });
        // Without a pace nobody can say what will be lost, and what is left is said all the same.
        let pace = credits::pace(desk, book, name, view.left.unit()).unwrap_or(Pace { used: 0 });
        let same = live.iter().enumerate();
        let same = same.filter(|(_, its)| its.view.left.unit() == view.left.unit());
        let lots = same.flat_map(|(of, its)| its.lots.iter().map(move |lot| (of, *lot)));
        let parts = lost(&lots.collect::<Vec<_>>(), pace, desk.now);
        for Part { at, left, lost, .. } in parts.into_iter().filter(|part| part.of == number) {
            let time = at.duration_since(desk.now);
            if time > most || left == 0 {
                continue;
            }
            let day = (at - SignedDuration::from_nanos(1)).to_zoned_datetime(desk.zone.clone());
            let about = if view.is_about { "about " } else { "" };
            let when = match time.as_hours() {
                0..24 => "within a day".to_owned(),
                hours => format!("in {}", span(SignedDuration::from_hours(hours / 24 * 24))),
            };
            let when = when.trim_end_matches(" 0h");
            let at_most = if view.at_most { "at most " } else { "" };
            let what = view.left.same_unit(left).short();
            let end = if lost == 0 {
                "At this pace it is used before that.".to_owned()
            } else {
                format!(
                    "At this pace about {} of it is lost.",
                    view.left.same_unit(lost).short()
                )
            };
            out.push(Warning {
                id: format!("credit-{name}-{}-{}", view.id, at.as_second()),
                text: format!(
                    "{at_most}{what} of {} on account {name} expires {about}{}, {when}. {end}{old}",
                    view.name,
                    day.strftime("%-d %b %Y"),
                ),
            });
        }
        out.extend(runs_out(desk, book, name, one).map(|text| Warning {
            id: format!("credit-{name}-{}-runs-out", view.id),
            text: text + &old,
        }));
    }
    // Each one begins a sentence.
    for Warning { text, .. } in &mut out {
        if let Some(rest) = text.strip_prefix("at most") {
            *text = format!("At most{rest}");
        }
    }
    out
}

/// A balance that something is taken from right now, and that is empty before the servers there end. Some
/// providers delete a server and its disk then.
fn runs_out(desk: crate::Desk<'_>, book: &Book<'_>, name: &str, one: &Known) -> Option<String> {
    let lasts = i64::try_from(one.view.lasts_seconds?).unwrap_or(i64::MAX / 2);
    let empty = one
        .read_at?
        .checked_add(SignedDuration::from_secs(lasts))
        .ok()?;
    let mut open = book.servers.iter().filter(|its| its.account == Some(name));
    let last = open
        .by_ref()
        .filter(|its| its.record.is_open())
        .map(|its| (its.server.reserved_end, &its.record.name))
        .max()?;
    if empty >= last.0 {
        return None;
    }
    let left = empty.duration_since(desk.now);
    let when = if left.is_positive() {
        format!("in about {}", span(left))
    } else {
        "by now".to_owned()
    };
    Some(format!(
        "{} on account {name} is used up {when} at its use right now, and server {} there runs for {} more. \
         The provider may end it then.",
        one.view.name,
        last.1,
        span(last.0.duration_since(desk.now)),
    ))
}

/// What every overview shows, for all accounts.
pub fn notices(seen: &Seen<'_>) -> Result<Vec<Notice>, Refusal> {
    let Seen {
        store,
        config,
        book,
        zone,
        ..
    } = *seen;
    let desk = crate::Desk {
        store,
        config,
        now: seen.snapshot.read_at,
        zone,
        // No warning is about a bill.
        lost: &[],
    };
    let mut out = Vec::new();
    for name in config.accounts.keys() {
        let (known, _) = credits::known(desk, book, name)?;
        let told = sentences(desk, book, name, &known).into_iter();
        out.extend(told.map(|Warning { id, text }| Notice {
            id,
            message: text.trim_end_matches('.').to_owned(),
            fix: "See all credits: anyrig credits".to_owned(),
            account: Some(name.clone()),
            server: None,
            page: Some(PAGE.to_owned()),
            since: None,
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_expires_first_is_used_first_and_the_rest_is_lost() {
        let now: Timestamp = "2026-12-01T00:00:00Z".parse().expect("a time");
        let days = |days: i64| now + SignedDuration::from_hours(days * 24);
        let lot = |of, left, day| {
            let expires = Some(days(day));
            let got = None;
            (of, Lot { left, got, expires })
        };
        // 300 in 30 days are 10 a day.
        let pace = Pace { used: 300 };
        // Two parts of one credit and two credits are the same.
        for other in [0, 1] {
            let parts = lost(&[lot(0, 500, 30), lot(other, 100, 15)], pace, now);
            let its: Vec<_> = parts.iter().map(|one| (one.at, one.lost)).collect();
            assert_eq!(its, [(days(15), 0), (days(30), 300)]);
        }
        let unused = lost(&[lot(0, 500, 30)], Pace { used: 0 }, now);
        assert_eq!(unused[0].lost, 500);
    }
}
