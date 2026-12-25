//! The ends that the fake cloud holds when a test wants it to be like one of the real clouds.

use anyrig_provider_contract::{Ends, Failure, FailureKind, Step};
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldEnds {
    pub ends: Ends,
    /// How long before its end a server can still get a later one.
    pub moves_before: SignedDuration,
}

impl HeldEnds {
    /// A schedule that knows only a time of day, in full minutes.
    pub const DAILY: Self = Self {
        ends: Ends {
            shortest: SignedDuration::from_mins(35),
            longest: Some(SignedDuration::from_hours(23)),
            longest_moved: Some(SignedDuration::from_hours(23)),
            step: Step::OfTheClock(SignedDuration::from_mins(1)),
            takes: SignedDuration::from_mins(5),
        },
        moves_before: SignedDuration::from_mins(35),
    };

    /// Whole hours from the moment that a server begins, which comes up to ten minutes after the question.
    pub const HOURLY: Self = Self {
        ends: Ends {
            shortest: SignedDuration::from_mins(70),
            longest: Some(SignedDuration::from_mins(48 * 60 + 10)),
            longest_moved: Some(SignedDuration::from_hours(8760)),
            step: Step::FromItsBegin {
                every: SignedDuration::from_hours(1),
                begins_within: SignedDuration::from_mins(10),
            },
            takes: SignedDuration::from_mins(5),
        },
        moves_before: SignedDuration::ZERO,
    };

    /// The end that a new server gets. Where steps count from its begin, it begins after half of the time that this
    /// may take.
    pub(crate) fn first(&self, now: Timestamp, asked: Timestamp) -> Result<Timestamp, Failure> {
        let end = match self.ends.step {
            Step::OfTheClock(every) => on_the_clock(every, asked),
            Step::FromItsBegin {
                every,
                begins_within,
            } => whole(now + begins_within / 2, every, asked)?,
        };
        let ahead = end.duration_since(now);
        // What begins sooner than it may ends sooner too.
        let shortest = match self.ends.step {
            Step::OfTheClock(_) => self.ends.shortest,
            Step::FromItsBegin { .. } => SignedDuration::ZERO,
        };
        if ahead < shortest || self.ends.longest.is_some_and(|longest| ahead > longest) {
            return Err(cannot("hold such an end"));
        }
        Ok(end)
    }

    pub(crate) fn later(
        &self,
        now: Timestamp,
        old: Timestamp,
        asked: Timestamp,
    ) -> Result<Timestamp, Failure> {
        if old.duration_since(now) < self.moves_before {
            return Err(cannot("move an end so late"));
        }
        let end = match self.ends.step {
            Step::OfTheClock(every) => on_the_clock(every, asked),
            Step::FromItsBegin { every, .. } => whole(old, every, asked)?,
        };
        let is_too_far = |longest| end.duration_since(now) > longest;
        if self.ends.longest_moved.is_some_and(is_too_far) {
            return Err(cannot("hold such an end"));
        }
        Ok(end)
    }
}

fn on_the_clock(every: SignedDuration, asked: Timestamp) -> Timestamp {
    let over = asked.as_second().rem_euclid(every.as_secs());
    Timestamp::from_second(asked.as_second() - over).expect("a time")
}

/// Refuses less than one step, as a cloud does that counts in them.
fn whole(from: Timestamp, every: SignedDuration, asked: Timestamp) -> Result<Timestamp, Failure> {
    let steps = asked
        .duration_since(from)
        .as_secs()
        .div_euclid(every.as_secs());
    if steps < 1 {
        return Err(cannot("give less than one whole step"));
    }
    Ok(from + SignedDuration::from_secs(steps * every.as_secs()))
}

fn cannot(what: &str) -> Failure {
    Failure::new(FailureKind::Unsupported, format!("fake: it cannot {what}"))
}
