//! Which ends the provider can hold. One that it cannot is refused before a person agrees to anything, and never
//! only after its money was set aside.

use anyrig_provider_contract::Step;
use anyrig_types::{
    cause::{Cause, Refusal},
    server::LATE,
    words::span,
};
use jiff::{SignedDuration, Timestamp};

use crate::{Lifecycle, PAUSE};

/// A provider that keeps whole seconds or less keeps the end that it was asked for, for every purpose here.
const SECOND: SignedDuration = SignedDuration::from_secs(1);
/// The longest that an end is waited for, whatever a provider takes. After [`LATE`] nobody counts as being at work
/// on a server any more.
const AT_MOST: SignedDuration = SignedDuration::from_secs(LATE.as_secs() - 30);

impl Lifecycle<'_> {
    /// How far a proved end may lie before the one that money is set aside for.
    pub(crate) fn step(&self) -> SignedDuration {
        match self.provider.ends().step {
            Step::OfTheClock(every) | Step::FromItsBegin { every, .. } => every.max(SECOND),
        }
    }

    /// The end that a server started `now` would have at the latest, and never one after the time that was asked
    /// for. Money is set aside until then and it is shown to the person, so nobody is told of an end that no
    /// server has. Refuses a time that the provider cannot hold.
    pub(crate) fn first_end(
        &self,
        now: Timestamp,
        time: SignedDuration,
    ) -> Result<Timestamp, Refusal> {
        let ends = self.provider.ends();
        let asked = now
            .checked_add(time)
            .map_err(|_| Refusal::new(Cause::Usage, "That time is too long", "Give fewer hours"))?;
        let end = first(ends.step, now, asked);
        self.check_longest(now, end)?;
        let ahead = end.duration_since(now);
        if ahead < ends.shortest {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} takes no end that is less than {} ahead, and this one is {}",
                    self.provider.name(),
                    span(ends.shortest),
                    span(ahead)
                ),
                format!("Ask for more than {}", span(ends.shortest)),
            ));
        }
        self.is_near_enough(ahead, ends.longest)?;
        Ok(end)
    }

    /// `end` is the one that a server started at `now` would have. The same start a moment later can bring more
    /// time, because the last full minute before its end may be a later one then. This is the end with the most.
    pub(crate) fn latest_soon(
        &self,
        now: Timestamp,
        end: Timestamp,
        time: SignedDuration,
    ) -> Timestamp {
        match self.provider.ends().step {
            Step::OfTheClock(_) => now.checked_add(time).unwrap_or(end),
            Step::FromItsBegin { .. } => end,
        }
    }

    /// The later end that a server would really get when this one is asked for. `old` is the end that it proved.
    /// Refuses one that the provider cannot hold, or would take too late.
    pub(crate) fn later_end(&self, old: Timestamp, asked: Timestamp) -> Result<Timestamp, Refusal> {
        if asked <= old {
            return Err(Refusal::new(
                Cause::Usage,
                "It already runs that long",
                "Give a later end",
            ));
        }
        let ends = self.provider.ends();
        let end = later(ends.step, old, asked);
        if end <= old {
            let step = span(self.step());
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} moves an end only by steps of {step}, and this asks for {} more",
                    self.provider.name(),
                    span(asked.duration_since(old))
                ),
                format!("Ask for at least {step} more"),
            ));
        }
        self.can_still_move(old)?;
        self.is_near_enough(end.duration_since(self.clock.now()), ends.longest_moved)?;
        Ok(end)
    }

    fn is_near_enough(
        &self,
        ahead: SignedDuration,
        longest: Option<SignedDuration>,
    ) -> Result<(), Refusal> {
        let Some(longest) = longest.filter(|longest| ahead > *longest) else {
            return Ok(());
        };
        let most = span(longest);
        Err(Refusal::new(
            Cause::Usage,
            format!(
                "{} takes no end that is more than {most} ahead, and this one is {}",
                self.provider.name(),
                span(ahead)
            ),
            if self.provider.abilities().end_moves {
                format!("Ask for {most} at most. A server that runs can get a later end")
            } else {
                format!("Ask for {most} at most")
            },
        ))
    }

    /// Refuses when the old end is so near that the provider would take a new one too late.
    fn can_still_move(&self, old: Timestamp) -> Result<(), Refusal> {
        let before = self.provider.moves_before();
        let left = old.duration_since(self.clock.now());
        if before.is_zero() || left >= before {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Unsupported,
            format!(
                "{} moves an end only until {} before it, and this server ends in {}",
                self.provider.name(),
                span(before),
                span(left)
            ),
            "Copy your work off the server, then start another one",
        ))
    }

    /// How long an end is asked for and waited for.
    pub(crate) fn takes(&self) -> SignedDuration {
        self.provider.ends().takes.min(AT_MOST)
    }

    /// How often that is, [`PAUSE`] apart.
    pub(crate) fn tries(&self) -> u32 {
        tries_in(self.takes())
    }
}

/// The latest end of a new server that is not after `asked`. When not even one step fits, it is `asked` itself, and
/// then it is refused as too near.
fn first(step: Step, now: Timestamp, asked: Timestamp) -> Timestamp {
    match step {
        Step::OfTheClock(every) => last_on_the_clock(every, asked),
        Step::FromItsBegin {
            every,
            begins_within,
        } => {
            let begin = now + begins_within;
            match last_from(begin, every, asked) {
                end if end > begin => end,
                _ => asked,
            }
        }
    }
}

/// The latest end that is not after `asked`, for a server that ends at `old` now. Counted from the begin of a server,
/// each of its ends is whole steps away from every other one, so `old` is as good as that begin, which not every
/// provider tells.
fn later(step: Step, old: Timestamp, asked: Timestamp) -> Timestamp {
    match step {
        Step::OfTheClock(every) => last_on_the_clock(every, asked),
        Step::FromItsBegin { every, .. } => last_from(old, every, asked),
    }
}

fn last_on_the_clock(every: SignedDuration, asked: Timestamp) -> Timestamp {
    if every <= SECOND {
        return asked;
    }
    let second = asked.as_second();
    Timestamp::from_second(second - second.rem_euclid(every.as_secs())).unwrap_or(asked)
}

/// `begin` itself when no whole step fits.
fn last_from(begin: Timestamp, every: SignedDuration, asked: Timestamp) -> Timestamp {
    let every = every.max(SECOND).as_secs();
    let steps = asked
        .duration_since(begin)
        .as_secs()
        .div_euclid(every)
        .max(0);
    begin + SignedDuration::from_secs(steps * every)
}

/// Never none at all, because an end that is not asked for is no end.
fn tries_in(takes: SignedDuration) -> u32 {
    let takes = takes.as_secs().max(0).unsigned_abs();
    let tries = takes.div_ceil(PAUSE.as_secs().unsigned_abs());
    u32::try_from(tries).unwrap_or(u32::MAX).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a time")
    }

    #[test]
    fn an_end_on_the_clock_is_never_after_the_one_that_was_asked_for() {
        let minutes = Step::OfTheClock(SignedDuration::from_mins(1));
        let now = at("2026-01-01T12:00:40.5Z");
        let asked = at("2026-01-01T14:07:40.5Z");
        let full = at("2026-01-01T14:07:00Z");
        assert_eq!(first(minutes, now, asked), full);
        assert_eq!(first(minutes, now, full), full);
        assert_eq!(later(minutes, at("2026-01-01T13:00:00Z"), asked), full);
        // Whole seconds are what most providers have, and they change nothing.
        assert_eq!(first(Step::OfTheClock(SECOND), now, asked), asked);
    }

    #[test]
    fn whole_hours_count_from_the_begin_and_never_on_the_clock() {
        let hours = Step::FromItsBegin {
            every: SignedDuration::from_hours(1),
            begins_within: SignedDuration::from_mins(10),
        };
        let now = at("2026-01-01T12:34:00Z");
        for (minutes, end) in [
            // Money reaches to the latest moment that an hour from the begin can come to.
            (70, "2026-01-01T13:44:00Z"),
            (129, "2026-01-01T13:44:00Z"),
            (130, "2026-01-01T14:44:00Z"),
            // No hour fits, so it stays as it was asked for and is refused.
            (69, "2026-01-01T13:43:00Z"),
            (5, "2026-01-01T12:39:00Z"),
        ] {
            let asked = now + SignedDuration::from_mins(minutes);
            assert_eq!(first(hours, now, asked), at(end), "{minutes}");
        }
        // It did begin three minutes after the question.
        let old = at("2026-01-01T13:37:00Z");
        for (asked, end) in [
            ("2026-01-01T14:37:00Z", "2026-01-01T14:37:00Z"),
            ("2026-01-01T16:36:59Z", "2026-01-01T15:37:00Z"),
            ("2026-01-01T14:36:59Z", "2026-01-01T13:37:00Z"),
        ] {
            assert_eq!(later(hours, old, at(asked)), at(end), "{asked}");
        }
    }

    #[test]
    fn an_end_is_asked_for_as_long_as_the_provider_takes_and_at_least_once() {
        assert_eq!(tries_in(SignedDuration::from_mins(5)), 30);
        assert_eq!(tries_in(SignedDuration::from_secs(11)), 2);
        assert_eq!(tries_in(SignedDuration::ZERO), 1);
        assert_eq!(tries_in(SignedDuration::from_secs(-5)), 1);
    }
}
