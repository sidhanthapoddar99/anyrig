//! Old looks become hours, and then they go. The hours stay for ever.

use anyrig_store::Store;
use anyrig_types::cause::Refusal;
use jiff::{SignedDuration, Timestamp};

use crate::{
    hours::{hour_of, hours},
    work,
};

/// How long every look is kept.
pub const LOOKS: SignedDuration = SignedDuration::from_hours(30 * 24);
/// An hour is written down only this long after its end, because a quiet time that began in it can still turn
/// out to be a long one. No setting calls a server idle later than this.
const SETTLED: SignedDuration = SignedDuration::from_hours(25);
/// How often it is worth doing.
const DUE: SignedDuration = SignedDuration::from_hours(24);

/// Puts old looks together, at most once a day.
pub fn when_due(store: &Store, idle_for: SignedDuration, now: Timestamp) -> Result<(), Refusal> {
    let last = store.thinned_at()?;
    // A clock that was set back must not stop it for good.
    let is_due = last.is_none_or(|last| now.duration_since(last).abs() >= DUE);
    if is_due {
        thin(store, idle_for, now)?;
    }
    Ok(())
}

/// Writes down every hour that is settled, and deletes the looks of those that are old. Both happen in one change
/// of the database, so there is no moment at which an hour is neither.
pub fn thin(store: &Store, idle_for: SignedDuration, now: Timestamp) -> Result<(), Refusal> {
    let before = |time: SignedDuration| {
        let at = now
            .checked_sub(time)
            .map_err(|e| Refusal::internal(format!("The clock is out of range: {e}")))?;
        // Whole hours only, so that an hour's looks are all there or all gone.
        hour_of(at)
    };
    let (settled, old) = (before(SETTLED)?, before(LOOKS)?);
    let work = work::of(&store.list(false)?.sound);
    for server in store.looked_at_before(settled)? {
        // All of them, also the newest, because a quiet time does not end with the hour.
        let looks = store.looks(&server, Timestamp::UNIX_EPOCH)?;
        let its = work.get(&server).map(Vec::as_slice).unwrap_or_default();
        let mut hours = hours(&looks, its, idle_for)?;
        hours.retain(|one| one.hour < settled);
        store.write(|change| {
            change.keep_hours(&server, &hours)?;
            change.forget_looks(&server, old)
        })?;
    }
    store.write(|change| change.thinned(now))
}
