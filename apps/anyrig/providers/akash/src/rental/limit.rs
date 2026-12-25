//! The end that the Console holds. It closes a deployment at a limit of whole hours from the start of its lease,
//! and says when that is. Nobody on the server can switch it off.
//!
//! The deposit on the network is a second end: when it is used up the lease closes, also while the Console is
//! down. It moves with each payment, so it is never the proof.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{
    console::{call::Caller, paths, refused::unreadable},
    seen::ids::{Dseq, Id},
};

pub(crate) const HOUR: SignedDuration = SignedDuration::from_hours(1);
/// The hours count from the start of the lease, which comes after the bids. This is the most that may pass
/// until then.
pub(crate) const UNTIL_LEASE: SignedDuration = SignedDuration::from_mins(10);
/// How much of it may be gone when the start comes here. The end was worked out a moment before, and without
/// this a start for exactly the shortest time would always be too short.
const BEFORE: SignedDuration = SignedDuration::from_mins(1);
/// The last requests take a moment too, so no lease is asked for so shortly before it would end too late.
const SPARE: SignedDuration = SignedDuration::from_mins(2);
/// The most that the Console takes with a start, and with each change after it.
pub(crate) const STEP: u32 = 48;
pub(crate) const MOST: u32 = 8760;
/// How often the end is asked for until it stands there, with two seconds between.
const LOOKS: u32 = 30;
/// How often one change is tried.
const TRIES: u32 = 3;

/// The whole hours in this time, rounded down, because an end later than the money reaches is never accepted.
pub(crate) fn hours(time: SignedDuration) -> u32 {
    u32::try_from(time.as_secs().div_euclid(HOUR.as_secs())).unwrap_or(0)
}

/// The limit for a start: whole hours that are over before `end`, when the lease starts by [`latest_lease`].
pub(crate) fn for_start(end: Timestamp, now: Timestamp) -> Result<u32, Failure> {
    let refusal =
        |why: &str, fix: &str| Err(Failure::new(FailureKind::Unsupported, why).with_fix(fix));
    match hours(end.duration_since(now) - (UNTIL_LEASE - BEFORE)) {
        0 => refusal(
            "Akash ends a server only after whole hours, and ten minutes go to the bids",
            "Ask for at least 1 hour and 10 minutes",
        ),
        hours if hours > STEP => refusal(
            "Akash starts a server for 48 hours at most",
            "Start with 48 hours, then extend it",
        ),
        hours => Ok(hours),
    }
}

/// The last moment at which a lease of so many hours is asked for, so that it is over before `end`.
pub(crate) fn latest_lease(end: Timestamp, hours: u32) -> Timestamp {
    end - SignedDuration::from_hours(i64::from(hours)) - SPARE
}

impl Caller {
    /// The end that the Console says, and never the one that anyrig asked for. It is written a little after the
    /// lease, so it is asked for during a minute.
    pub(crate) async fn proved_end(&self, id: &Id) -> Result<Option<Timestamp>, Failure> {
        for look in 0..LOOKS {
            if look > 0 {
                self.rest(2).await;
            }
            let limit = self.limit(&id.dseq).await?;
            // Without a limit it is paid for as long as the account has credits, whatever else stands there.
            if limit.runtime_limit_hours.is_none() || limit.runtime_ends_at.is_some() {
                return Ok(limit
                    .runtime_ends_at
                    .filter(|_| limit.runtime_limit_hours.is_some()));
            }
        }
        Ok(None)
    }

    /// Raises the limit to the last whole hour before `end`. It is the total that is sent and not the
    /// difference, so that asking twice adds nothing.
    pub(crate) async fn move_end(&self, id: &Id, end: Timestamp) -> Result<(), Failure> {
        // It looks at the owner first. Without a lease the Console would still take the new limit.
        if self.known(id).await?.live_lease().is_none() {
            return Err(Failure::new(
                FailureKind::Unsupported,
                "This server no longer runs on Akash, so there is no end to move",
            )
            .with_fix("End it, so that its deposit comes back, then start another one"));
        }
        let limit = self.limit(&id.dseq).await?;
        let (Some(mut held), Some(ends_at)) = (limit.runtime_limit_hours, limit.runtime_ends_at)
        else {
            return Err(Failure::new(
                FailureKind::Unsupported,
                "This server has no end that Akash's Console holds, so there is none to move",
            )
            .with_fix("Start another server for the rest of the work"));
        };
        let wanted = wanted(held, ends_at, end)?;
        while held < wanted {
            held = self.raise(&id.dseq, held, wanted.min(held + STEP)).await?;
        }
        Ok(())
    }

    /// One change, and what the Console holds after it. Never a limit of nothing, because that takes the end
    /// away.
    async fn raise(&self, dseq: &Dseq, held: u32, next: u32) -> Result<u32, Failure> {
        let body = json!({ "data": { "runtimeLimitHours": next } });
        let path = paths::settings(dseq);
        let mut last = None;
        for _ in 0..TRIES {
            let asked = self.change::<Value>("PATCH", &path, Some(&body)).await;
            let now = self.limit(dseq).await?.runtime_limit_hours;
            match now {
                Some(now) if now >= next => return Ok(now),
                Some(now) if now == held => {}
                _ => {
                    return Err(unreadable(
                        "a new limit",
                        format!("it is now {now:?} hours"),
                    ));
                }
            }
            match asked {
                // Somebody changed it at the same time, or nobody knows. The total can be sent again.
                Err(why) if why.failure.may_have_happened() => last = Some(why.failure),
                Err(why) => return Err(why.into()),
                Ok(_) => last = Some(unreadable("a new limit", "it still has the old one")),
            }
            self.rest(2).await;
        }
        Err(last.unwrap_or_else(|| unreadable("a new limit", "it still has the old one")))
    }
}

/// The new total in hours. Refused before any change when it would be no more than the old one.
fn wanted(held: u32, ends_at: Timestamp, end: Timestamp) -> Result<u32, Failure> {
    let start = ends_at - SignedDuration::from_hours(i64::from(held));
    let wanted = hours(end.duration_since(start));
    let refusal =
        |why: &str, fix: &str| Err(Failure::new(FailureKind::Unsupported, why).with_fix(fix));
    if wanted <= held {
        return refusal(
            "Akash extends a server by whole hours",
            "Ask for at least one hour more",
        );
    }
    if wanted > MOST {
        return refusal(
            "Akash runs a server for a year at most",
            "Start another server for the rest of the work",
        );
    }
    Ok(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("a time")
    }

    #[test]
    fn a_start_never_asks_for_more_hours_than_its_end_allows() {
        let now = at("2026-12-25T12:00:00Z");
        for (end, hours) in [
            ("2026-12-25T13:10:00Z", 1),
            ("2026-12-25T15:00:00Z", 2),
            ("2026-12-25T15:08:59Z", 2),
            ("2026-12-25T15:10:00Z", 3),
            ("2026-12-27T12:10:00Z", 48),
        ] {
            let end = at(end);
            // The clock went on since the end was worked out.
            for now in [now, now + SignedDuration::from_secs(1)] {
                assert_eq!(for_start(end, now), Ok(hours), "{end}");
                let latest = latest_lease(end, hours);
                assert!(latest + HOUR * i32::try_from(hours).expect("few") < end);
                assert!(latest >= now + SignedDuration::from_mins(6), "{end}");
            }
        }
        for wrong in [
            "2026-12-25T11:00:00Z",
            "2026-12-25T13:08:59Z",
            "2026-12-27T13:10:00Z",
        ] {
            for_start(at(wrong), now).expect_err(wrong);
        }
    }

    #[test]
    fn an_extension_is_rounded_down_and_never_sent_for_nothing() {
        let ends = at("2026-12-25T14:03:20Z");
        assert_eq!(wanted(2, ends, at("2026-12-25T15:33:20Z")), Ok(3));
        assert_eq!(wanted(2, ends, at("2026-12-29T18:03:20Z")), Ok(102));
        for wrong in [
            "2026-12-25T13:03:20Z",
            "2026-12-25T14:03:20Z",
            "2026-12-25T15:03:19Z",
            "2027-12-26T14:03:20Z",
        ] {
            wanted(2, ends, at(wrong)).expect_err(wrong);
        }
    }
}
