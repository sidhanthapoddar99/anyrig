//! Each run is summed up once, after its end, and the sum is kept for ever.

use std::collections::BTreeSet;

use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, Record, Run},
    used::RunUse,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    run_use::{Ran, sum_up},
    seconds::Seconds,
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
    let records = store.list(false)?.sound;
    let ended = |record: &Record| match &record.body {
        Body::Run(run) => end(run),
        _ => None,
    };
    for record in &records {
        let Some(ago) = ended(record).map(|at| now.duration_since(at)) else {
            continue;
        };
        if !(SETTLED..=LATE).contains(&ago) || store.run_use(&record.id)?.is_some() {
            continue;
        }
        if let Some(used) = work_out(store, record, &records)?.filter(|used| used.seconds_seen > 0)
        {
            store.write(|change| change.keep_run_use(&used))?;
        }
    }
    Ok(())
}

/// When a run ended, if somebody saw it. The record of one whose anyrig died is closed by whoever comes next,
/// maybe hours later, and it has no code. A time and a cost out of that moment would be wrong, and kept for ever.
fn end(run: &Run) -> Option<Timestamp> {
    run.ended_at.filter(|_| run.exit_code.is_some())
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
    let Some((on, server)) = on.and_then(|on| Some((on, on.server()?))) else {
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
        server,
        alone: is_alone(record, run, ended_at, records),
    };
    let seen = store.seen(record)?;
    Ok(Some(sum_up(&ran, seen.as_ref())))
}

/// Whether no other command was open on the same server at any moment of this one.
fn is_alone(record: &Record, run: &Run, ended_at: Timestamp, records: &[Record]) -> bool {
    let overlaps: BTreeSet<_> = records
        .iter()
        .filter(|other| other.id != record.id)
        .filter_map(|other| match &other.body {
            Body::Run(its) if its.server == run.server => Some((other, its.ended_at)),
            _ => None,
        })
        .filter(|(other, its_end)| {
            other.created_at < ended_at && its_end.is_none_or(|end| end > record.created_at)
        })
        .map(|(other, _)| &other.id)
        .collect();
    overlaps.is_empty()
}
