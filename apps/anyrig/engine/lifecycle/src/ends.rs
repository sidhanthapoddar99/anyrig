//! Which ends the provider can hold. One that it cannot is refused before a person agrees to anything, and never
//! only after its money was set aside.

use anyrig_types::{
    cause::{Cause, Refusal},
    words::span,
};
use jiff::{SignedDuration, Timestamp};

use crate::{Lifecycle, PAUSE};

/// A provider that keeps whole seconds or less keeps the end that it was asked for, for every purpose here.
const SECOND: SignedDuration = SignedDuration::from_secs(1);

impl Lifecycle<'_> {
    /// How far a proved end may lie before the one that was asked for, because the provider rounds it down.
    pub(crate) fn step(&self) -> SignedDuration {
        self.provider.ends().step.max(SECOND)
    }

    /// The end that the provider would really keep: the last step that is not after this one. Money is set aside
    /// until then and it is shown to the person, so nobody is told of an end that no server has.
    pub(crate) fn kept(&self, end: Timestamp) -> Timestamp {
        last_step(self.step(), end)
    }

    /// Refuses an end that is too near or too far for the provider. `end` is one that [`Self::kept`] gave.
    pub(crate) fn can_hold(&self, end: Timestamp) -> Result<(), Refusal> {
        let ends = self.provider.ends();
        let ahead = end.duration_since(self.clock.now());
        let name = self.provider.name();
        if ahead < ends.shortest {
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{name} takes no end that is less than {} ahead, and this one is {}",
                    span(ends.shortest),
                    span(ahead)
                ),
                format!("Ask for more than {}", span(ends.shortest)),
            ));
        }
        match ends.longest.filter(|longest| ahead > *longest) {
            None => Ok(()),
            Some(longest) => Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{name} takes no end that is more than {} ahead, and this one is {}",
                    span(longest),
                    span(ahead)
                ),
                if self.provider.abilities().end_moves {
                    format!(
                        "Ask for {} at most. A server that runs can get a later end",
                        span(longest)
                    )
                } else {
                    format!("Ask for {} at most", span(longest))
                },
            )),
        }
    }

    /// Refuses when the old end is so near that the provider would take a new one too late.
    pub(crate) fn can_still_move(&self, old: Timestamp) -> Result<(), Refusal> {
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

    /// How often an end is asked for and looked at, [`PAUSE`] apart, until the provider had the time it takes.
    pub(crate) fn tries(&self) -> u32 {
        tries_in(self.provider.ends().takes)
    }
}

fn last_step(step: SignedDuration, end: Timestamp) -> Timestamp {
    if step <= SECOND {
        return end;
    }
    let second = end.as_second();
    Timestamp::from_second(second - second.rem_euclid(step.as_secs())).unwrap_or(end)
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

    #[test]
    fn a_kept_end_is_never_after_the_one_that_was_asked_for() {
        let at = |text: &str| text.parse::<Timestamp>().expect("a time");
        let minute = SignedDuration::from_mins(1);
        let asked = at("2026-01-01T14:07:40.5Z");
        assert_eq!(last_step(minute, asked), at("2026-01-01T14:07:00Z"));
        assert_eq!(
            last_step(minute, at("2026-01-01T14:07:00Z")),
            at("2026-01-01T14:07:00Z")
        );
        // Whole seconds are what every provider had before, and they change nothing.
        assert_eq!(last_step(SECOND, asked), asked);
    }

    #[test]
    fn an_end_is_asked_for_as_long_as_the_provider_takes_and_at_least_once() {
        assert_eq!(tries_in(SignedDuration::from_mins(5)), 30);
        assert_eq!(tries_in(SignedDuration::from_secs(11)), 2);
        assert_eq!(tries_in(SignedDuration::ZERO), 1);
        assert_eq!(tries_in(SignedDuration::from_secs(-5)), 1);
    }
}
