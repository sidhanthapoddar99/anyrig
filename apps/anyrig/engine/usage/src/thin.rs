//! What is kept, and for how long. Each look at a server is kept for 30 days, and the samples of a run for 30 days
//! after its end. Before they go they become hours of the server and the sum of the run, and those stay for ever.
//! So a home grows with what is done in a month, and not with its age.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::{Body, Record},
    sample::KEPT_FOR,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    hours::{hour_of, hours},
    runs,
    seen::Samples,
    work,
};

/// An hour is written down only this long after its end, because a quiet time that began in it can still turn
/// out to be a long one. No setting calls a server idle later than this.
pub(crate) const SETTLED: SignedDuration = SignedDuration::from_hours(25);
/// How often it is worth doing.
const DUE: SignedDuration = SignedDuration::from_hours(24);

/// Tidies up, at most once a day.
pub fn when_due(store: &Store, idle_for: SignedDuration, now: Timestamp) -> Result<(), Refusal> {
    let last = store.thinned_at()?;
    // A clock that was set back must not stop it for good.
    let is_due = last.is_none_or(|last| now.duration_since(last).abs() >= DUE);
    if is_due {
        thin(store, idle_for, now)?;
    }
    Ok(())
}

/// Writes down every hour that is settled, and what each run used whose samples are old. Then it deletes the old
/// looks and samples. For each server and each run all of it is one change of the database, so there is no moment
/// at which something is neither here nor there.
pub fn thin(store: &Store, idle_for: SignedDuration, now: Timestamp) -> Result<(), Refusal> {
    let before = |time: SignedDuration| {
        let at = now
            .checked_sub(time)
            .map_err(|e| Refusal::internal(format!("The clock is out of range: {e}")))?;
        // Whole hours only, so that an hour's looks are all there or all gone.
        hour_of(at)
    };
    let (settled, old) = (before(SETTLED)?, before(KEPT_FOR)?);
    // The looks at a run are all that is known of it, and nobody else may have been here since it ended. Those that
    // ended before the last time have their sum by now.
    let last = store.thinned_at()?.unwrap_or(Timestamp::UNIX_EPOCH);
    runs::settle_since(store, now, now.duration_since(last).abs() + DUE)?;
    let records = store.list(false)?.sound;
    let work = work::of(store, &records)?;
    let mut sampled: BTreeMap<&RecordId, Vec<&Record>> = BTreeMap::new();
    for record in &records {
        if let Body::Run(run) = &record.body
            && run.sampled.is_some()
        {
            sampled.entry(&run.server).or_default().push(record);
        }
    }
    let seen = store.looked_at_before(settled)?;
    let servers: BTreeSet<_> = seen.iter().chain(sampled.keys().copied()).collect();
    for server in servers {
        // Every one that is still there, because a quiet time does not end with the hour. An hour that was written
        // down before stays as it is.
        let looks = store.looks(server, Timestamp::UNIX_EPOCH)?;
        let runs = sampled.get(server).map(Vec::as_slice).unwrap_or_default();
        let samples = Samples::of_runs(store, runs.iter().map(|run| &run.id))?;
        let its = work.get(server).map(Vec::as_slice).unwrap_or_default();
        let mut hours = hours(&looks, &samples, its, idle_for)?;
        hours.retain(|one| one.hour < settled);
        store.write(|change| {
            change.keep_hours(server, &hours)?;
            change.forget_looks(server, old)
        })?;
        for run in runs {
            forget_samples(store, run, old, now)?;
        }
    }
    store.write(|change| change.thinned(now))
}

/// Deletes the samples of a run that ended before `old`. One that is still open keeps them.
fn forget_samples(
    store: &Store,
    record: &Record,
    old: Timestamp,
    now: Timestamp,
) -> Result<(), Refusal> {
    let mut record = record.clone();
    let Body::Run(run) = &mut record.body else {
        return Ok(());
    };
    let end = run.ended_at.or(run.lost_at);
    if end.is_none_or(|end| end >= old) {
        return Ok(());
    }
    run.sampled = None;
    record.changed_at = now;
    // While its samples are still there. Nothing for one whose end nobody saw.
    let used = runs::used(store, &record.id)?;
    store.write(|change| {
        if let Some(used) = used.filter(|used| used.seconds_seen > 0) {
            change.keep_run_use(&used)?;
        }
        change.remove_samples(&record.id)?;
        change.put(&record)
    })
}
