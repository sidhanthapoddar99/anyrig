//! What was seen of the rented servers, for a report of what they cost.

use std::collections::BTreeMap;

use anyrig_config::Config;
use anyrig_store::{Records, Store};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::HourUse,
    record::{Body, Record},
};
use jiff::{SignedDuration, Timestamp};

use crate::{hours::Kept, work};

/// The hours of every rented server that was still there at this moment, by server. An own server is not among them,
/// because nobody bills it. A server that nobody looks at from outside has only what the samples of its runs say.
///
/// The money stands below this crate, so each face hands this function in where it asks for a report.
pub fn hours_seen(
    store: &Store,
    records: &Records,
    config: &Config,
    from: Timestamp,
) -> Result<BTreeMap<RecordId, Vec<HourUse>>, Refusal> {
    let work = work::of(store, &records.sound)?;
    let mut sampled: BTreeMap<&RecordId, Vec<&Record>> = BTreeMap::new();
    for record in &records.sound {
        if let Body::Run(run) = &record.body
            && run.sampled.is_some()
        {
            sampled.entry(&run.server).or_default().push(record);
        }
    }
    let idle_for = SignedDuration::from_mins(config.usage.idle_minutes.into());
    let mut all = BTreeMap::new();
    for record in &records.sound {
        let Body::Server(server) = &record.body else {
            continue;
        };
        if server.gone_at.is_some_and(|gone| gone < from) {
            continue;
        }
        let kept = Kept {
            store,
            server: &record.id,
            work: work.get(&record.id).map_or(&[], Vec::as_slice),
            idle_for,
        };
        let runs = sampled.get(&record.id).map_or(&[][..], Vec::as_slice);
        let ended = |run: &Record| match &run.body {
            Body::Run(run) => run.ended_at,
            _ => None,
        };
        let hours = kept.hours(from, runs.iter().map(|run| (&run.id, ended(run))))?;
        if !hours.is_empty() {
            all.insert(record.id.clone(), hours);
        }
    }
    Ok(all)
}
