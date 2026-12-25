//! When units expire whose provider names no date. It is worked out from the readings of the balance.

use anyrig_store::money::{KeptAmount, KeptBalance};
use jiff::{SignedDuration, Timestamp};

/// How long the units of this name last after they were given, where that is known. It goes by the unit and not
/// by the provider, because the engine names none. The 90 days of compute units come from people who use them and
/// not from a page of their provider, so a date from here is always shown as "about".
const LASTING: [(&str, i64); 1] = [("compute units", 90)];

/// A part of a balance that came at one time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lot {
    /// In the number that the balance is kept in: thousandths, or millionths of a dollar.
    pub(crate) left: u64,
    /// When the reading rose. Nothing for what was there before the first reading.
    pub(crate) got: Option<Timestamp>,
    pub(crate) expires: Option<Timestamp>,
}

/// The parts of the newest reading, oldest first. A rise is a grant of that size, on the day of the reading that
/// shows it. A fall is taken from the oldest part first, because those units are used first. What was given and
/// used between two readings is not seen, so a grant is never larger than it was.
pub(crate) fn lots(history: &[KeptBalance]) -> Vec<Lot> {
    let days = |unit: &str| LASTING.iter().find(|(its, _)| *its == unit);
    let mut lots: Vec<Lot> = Vec::new();
    let mut before = None;
    for reading in history {
        let KeptAmount::Thousandths(now) = reading.left else {
            continue;
        };
        let expires = days(&reading.unit).and_then(|(_, days)| {
            let time = SignedDuration::from_hours(days * 24);
            reading.read_at.checked_add(time).ok()
        });
        match before {
            None => lots.push(Lot {
                left: now,
                got: None,
                expires: None,
            }),
            Some(before) if now > before => lots.push(Lot {
                left: now - before,
                got: Some(reading.read_at),
                expires,
            }),
            Some(before) => {
                let mut gone = before - now;
                for lot in &mut lots {
                    let part = gone.min(lot.left);
                    lot.left -= part;
                    gone -= part;
                }
            }
        }
        before = Some(now);
    }
    lots.retain(|lot| lot.left > 0);
    // Units that a reading still shows after their day did not expire on it, so nobody knows when they do.
    let last = history.last().map(|reading| reading.read_at);
    for lot in &mut lots {
        lot.expires = lot.expires.filter(|at| Some(*at) > last);
    }
    lots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rise_is_a_grant_and_the_oldest_units_go_first() {
        let reading = |day: &str, units: u64| KeptBalance {
            id: "units".to_owned(),
            name: "Compute units".to_owned(),
            unit: "compute units".to_owned(),
            left: KeptAmount::Thousandths(units * 1000),
            first: None,
            per_hour: None,
            worth: None,
            expires: None,
            only_for: Vec::new(),
            read_at: format!("{day}T00:00:00Z").parse().expect("a time"),
        };
        let history = [
            reading("2026-01-01", 100),
            reading("2026-01-10", 300),
            reading("2026-01-20", 250),
        ];
        let day = |text: &str| Some(format!("{text}T00:00:00Z").parse().expect("a time"));
        let old = Lot {
            left: 50_000,
            got: None,
            expires: None,
        };
        let new = Lot {
            left: 200_000,
            got: day("2026-01-10"),
            expires: day("2026-04-10"),
        };
        assert_eq!(lots(&history), [old, new]);
        // After the day on which the grant should have gone it is still there.
        let later = history.into_iter().chain([reading("2026-04-11", 250)]);
        let later = lots(&later.collect::<Vec<_>>());
        assert!(later.iter().all(|lot| lot.expires.is_none()), "{later:?}");
    }
}
