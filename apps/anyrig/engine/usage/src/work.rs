//! When anyrig itself had something open on a server.

use std::collections::BTreeMap;

use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    record::{Body, Record},
};

use crate::idle::Work;

/// The commands and the copies of each server, out of these records. A copy to or from a bucket has no record of its
/// own, and the server is at work on it all the same.
pub(crate) fn of(
    store: &Store,
    records: &[Record],
) -> Result<BTreeMap<RecordId, Vec<Work>>, Refusal> {
    let mut all: BTreeMap<RecordId, Vec<Work>> = BTreeMap::new();
    for record in records {
        let (server, to) = match &record.body {
            // One that nobody follows any more may still be there, and then no time after it was idle for certain.
            Body::Run(run) => (&run.server, run.ended_at),
            Body::Copy(copy) => (&copy.server, copy.ended_at),
            Body::Server(_)
            | Body::OwnServer(_)
            | Body::Reservation(_)
            | Body::Statement(_)
            | Body::Kept(_) => continue,
        };
        let from = record.created_at;
        all.entry(server.clone())
            .or_default()
            .push(Work { from, to });
    }
    for copy in store.server_copies(None)? {
        let Some(server) = copy.server else {
            continue;
        };
        all.entry(server).or_default().push(Work {
            from: copy.started_at,
            to: copy.ended_at,
        });
    }
    Ok(all)
}
