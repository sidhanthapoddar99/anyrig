//! Each run is summed up once, after its end, and the sum is kept for ever.

use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, EndedBy, Record, Run},
    used::RunUse,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    run_use::{Ran, sum_up},
    seen,
};

/// Whoever ran the command still keeps the last that it saw. Another program waits that long.
const SETTLED: SignedDuration = SignedDuration::from_mins(2);
/// A run that nobody saw anything of is not looked for again after this.
const LATE: SignedDuration = SignedDuration::from_hours(48);

/// What this run used, from what is kept or worked out now. Nothing while it still runs, and nothing when nobody
/// saw how it ended.
pub fn used(store: &Store, id: &RecordId) -> Result<Option<RunUse>, Refusal> {
    if let Some(kept) = store.run_use(id)? {
        return Ok(Some(kept));
    }
    let record = run(store, id)?;
    work_out(store, &record, &store.list(false)?.sound)
}

/// Works it out and keeps it, once somebody saw something of it.
pub fn keep(store: &Store, id: &RecordId) -> Result<Option<RunUse>, Refusal> {
    let used = used(store, id)?;
    if let Some(used) = used.as_ref().filter(|used| used.seconds_seen > 0) {
        store.write(|change| change.keep_run_use(used))?;
    }
    Ok(used)
}

/// Sums up every run that ended lately and has no sum yet, such as one whose program was killed right behind it.
pub fn settle(store: &Store, now: Timestamp) -> Result<(), Refusal> {
    settle_since(store, now, LATE)
}

/// The same for every run that ended in this time.
pub(crate) fn settle_since(
    store: &Store,
    now: Timestamp,
    most: SignedDuration,
) -> Result<(), Refusal> {
    let records = store.list(false)?.sound;
    let ended = |record: &Record| match &record.body {
        Body::Run(run) => end(run),
        _ => None,
    };
    for record in &records {
        let Some(ago) = ended(record).map(|at| now.duration_since(at)) else {
            continue;
        };
        if !(SETTLED..=most).contains(&ago) || store.run_use(&record.id)?.is_some() {
            continue;
        }
        if let Some(used) = work_out(store, record, &records)?.filter(|used| used.seconds_seen > 0)
        {
            store.write(|change| change.keep_run_use(&used))?;
        }
    }
    Ok(())
}

/// When a run ended, if somebody saw it. A time and a cost out of another moment would be wrong, and kept for ever.
fn end(run: &Run) -> Option<Timestamp> {
    let is_seen = EndedBy::is_end_seen(run.exit_code, run.ended_by);
    run.ended_at.filter(|_| is_seen)
}

/// The record of a run, or why there is none.
pub fn run(store: &Store, id: &RecordId) -> Result<Record, Refusal> {
    match store.get(id)? {
        Some(Row::Sound(record)) if matches!(record.body, Body::Run(_)) => Ok(*record),
        Some(Row::Damaged(_)) => Err(Refusal::new(
            Cause::RecordDamaged,
            format!("The record of run {id} cannot be read"),
            "See what is wrong: anyrig status",
        )),
        Some(Row::Sound(_)) | None => Err(Refusal::new(
            Cause::NotFound,
            format!("There is no run {id} here"),
            "See the runs with their IDs: anyrig history --json",
        )),
    }
}

fn work_out(store: &Store, record: &Record, records: &[Record]) -> Result<Option<RunUse>, Refusal> {
    let Body::Run(run) = &record.body else {
        return Ok(None);
    };
    let Some(ended_at) = end(run) else {
        return Ok(None);
    };
    let on = records.iter().find(|one| one.id == run.server);
    let is_a_server = |on: &&Record| on.server().is_some() || on.own_server().is_some();
    let Some(on) = on.filter(is_a_server) else {
        return Err(Refusal::new(
            Cause::RecordDamaged,
            format!(
                "The record of server {} cannot be read, so nobody can tell what run {} had",
                run.server, record.id
            ),
            "See what is wrong: anyrig status",
        ));
    };
    let ran = Ran {
        record,
        run,
        ended_at,
        on,
        alone: is_alone(record, run, ended_at, records),
    };
    let seen = seen::of_run(store, record)?;
    Ok(Some(sum_up(&ran, seen.as_ref())))
}

/// Whether no other command was open on the same server at any moment of this one.
fn is_alone(record: &Record, run: &Run, ended_at: Timestamp, records: &[Record]) -> bool {
    let mut others = records.iter().filter(|other| other.id != record.id);
    !others.any(|other| match &other.body {
        // One without an end may still run, also when nobody follows it any more.
        Body::Run(its) if its.server == run.server => {
            let is_over = its.ended_at.is_some_and(|end| end <= record.created_at);
            other.created_at < ended_at && !is_over
        }
        _ => false,
    })
}
