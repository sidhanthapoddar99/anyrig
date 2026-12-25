//! When the service does what. Nothing here asks a provider or waits.

use std::collections::BTreeSet;

use anyrig_actions::Open;
use anyrig_types::server::LATE;
use jiff::{SignedDuration, Timestamp};

/// How long after an end the service looks whether it came.
const AFTER_AN_END: SignedDuration = SignedDuration::from_secs(20);

/// How often it does each of its things.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    /// How often it looks whether anything changed in its home. That asks no provider.
    pub tick: SignedDuration,
    /// The longest time between two looks at the open servers.
    pub look: SignedDuration,
    /// How soon it looks at a server that it has not seen yet, and again after something could not be settled.
    /// Each time after that it is twice as long.
    pub again: SignedDuration,
    pub prices: SignedDuration,
    /// How long it stays when there is nothing left to watch.
    pub linger: SignedDuration,
    /// How long the web page stays there after the last browser left it.
    pub page: SignedDuration,
}

impl Rhythm {
    pub const USUAL: Self = Self {
        tick: SignedDuration::from_secs(1),
        look: SignedDuration::from_mins(5),
        again: SignedDuration::from_secs(15),
        prices: SignedDuration::from_hours(1),
        linger: SignedDuration::from_mins(1),
        page: SignedDuration::from_mins(10),
    };

    /// How long it leaves alone what it could not settle this many times in a row.
    pub(crate) fn after(&self, troubles: u32) -> SignedDuration {
        let twice = 1_i32 << troubles.saturating_sub(1).min(10);
        (self.again * twice).min(self.look)
    }

    /// When it looks at the servers again, after a look at `last` that saw the servers `seen`.
    pub(crate) fn next(
        &self,
        last: Timestamp,
        open: &[Open],
        seen: &BTreeSet<String>,
        troubles: u32,
    ) -> Timestamp {
        let usual = if troubles > 0 {
            self.after(troubles)
        } else if open.iter().all(|one| seen.contains(&one.id)) {
            self.look
        } else {
            self.again
        };
        let ends = open.iter().flat_map(|one| {
            // It should be gone by the first. Past the second it is ended, because its own end did not come.
            [one.end, one.until.map(|until| until + LATE)]
        });
        let ends = ends.flatten().map(|end| end + AFTER_AN_END);
        ends.filter(|at| *at > last)
            .fold(last + usual, Timestamp::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAST: Timestamp = Timestamp::UNIX_EPOCH;

    fn open(end: Option<i64>, until: Option<i64>) -> Open {
        let at = |seconds| LAST + SignedDuration::from_secs(seconds);
        Open {
            id: "one".to_owned(),
            end: end.map(at),
            until: until.map(at),
            is_halfway: false,
            job: None,
        }
    }

    fn next(open: &[Open], troubles: u32) -> i64 {
        let seen = BTreeSet::from(["one".to_owned()]);
        let next = Rhythm::USUAL.next(LAST, open, &seen, troubles);
        next.duration_since(LAST).as_secs()
    }

    #[test]
    fn it_looks_every_few_minutes_and_right_after_an_end_and_when_that_is_late() {
        assert_eq!(next(&[], 0), 300);
        assert_eq!(next(&[open(Some(7200), Some(7200))], 0), 300);
        assert_eq!(next(&[open(Some(60), Some(60))], 0), 80);
        // The end is over, and the server is ended ten minutes after it.
        assert_eq!(next(&[open(Some(-500), Some(-500))], 0), 120);
        assert_eq!(next(&[open(Some(-9000), Some(-9000))], 0), 300);
        assert_eq!(next(&[open(None, None)], 0), 300, "nobody can read it");
        let new = Open {
            id: "two".to_owned(),
            ..open(Some(7200), Some(7200))
        };
        assert_eq!(next(&[new], 0), 15, "nobody has seen it yet");
    }

    /// The driver of a GPU keeps no counter, so what lies between two looks is known only while they are near.
    #[test]
    fn two_looks_in_a_row_are_near_enough_for_a_gpu() {
        assert!(Rhythm::USUAL.look < anyrig_usage::between::FAR_FOR_GPU);
    }

    #[test]
    fn after_trouble_it_looks_sooner_and_then_less_and_less_often() {
        let all = [1, 2, 3, 4, 5, 6, 40].map(|troubles| next(&[], troubles));
        assert_eq!(all, [15, 30, 60, 120, 240, 300, 300]);
    }
}
