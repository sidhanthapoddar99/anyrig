//! When anyrig itself had something open on a server.

use std::collections::BTreeMap;

use anyrig_types::{
    id::RecordId,
    record::{Body, Record},
};

use crate::idle::Work;

/// The commands and the copies of each server, out of these records.
pub(crate) fn of(records: &[Record]) -> BTreeMap<RecordId, Vec<Work>> {
    let mut all: BTreeMap<RecordId, Vec<Work>> = BTreeMap::new();
    for record in records {
        let (server, to) = match &record.body {
            // One that nobody follows any more may still be there, and then no time after it was idle for certain.
            Body::Run(run) => (&run.server, run.ended_at),
            Body::Copy(copy) => (&copy.server, copy.ended_at),
            Body::Server(_) | Body::OwnServer(_) | Body::Reservation(_) | Body::Statement(_) => {
                continue;
            }
        };
        let from = record.created_at;
        all.entry(server.clone())
            .or_default()
            .push(Work { from, to });
    }
    all
}
