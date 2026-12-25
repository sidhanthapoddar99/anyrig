//! One look at all servers of an account, in place of a question for each.
//!
//! Fifty servers that run as they should are the usual case, and they need no more than this one answer. It only
//! ever says that all is well. Whatever it does not show, and whatever looks different in it, is asked about alone
//! and in full, so an empty or a short answer ends nothing and closes no record.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use anyrig_base::{proof::Proof, together::together};
use anyrig_provider_contract::{Machine, OwnEnd};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{LATE, ServerState},
};

use crate::{AtWork, Lifecycle};

/// What the provider showed, by its own IDs.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    shown: BTreeMap<String, Machine>,
    /// Those that it gives no answer about, and why. Nothing about them is due, so nobody asks again now.
    silent: BTreeMap<RecordId, Refusal>,
}

impl Seen {
    pub(crate) fn of(&self, record: &Record) -> Option<&Machine> {
        self.shown.get(record.server()?.provider_id.as_ref()?)
    }

    pub(crate) fn silent(&self, id: &RecordId) -> Option<&Refusal> {
        self.silent.get(id)
    }

    fn hears_nothing<'a>(&mut self, of: impl Iterator<Item = &'a Record>, why: &Refusal) {
        self.silent
            .extend(of.map(|record| (record.id.clone(), why.clone())));
    }
}

impl Lifecycle<'_> {
    /// Whether one look at all servers can say that this one is well: its start was finished, nobody has left the
    /// job that was to end it, and its end is not near. The others are settled before that look, because it may have
    /// to wait, and an end never does.
    pub(crate) fn can_be_well(&self, record: &Record) -> bool {
        record.server().is_some_and(|server| {
            let left = server.reserved_end.duration_since(self.clock.now());
            let has_its_job = |job| matches!(AtWork::is_left(self.home, job), Ok(false));
            server.state == ServerState::Proved
                && left > LATE
                && server.job.as_ref().is_none_or(has_its_job)
        })
    }

    /// Asks once for each region.
    pub(crate) async fn look_at_all(&self, records: &[Record], answer: Duration) -> Seen {
        let mut seen = Seen::default();
        // Whether a server can still make its call, only the exact question tells. One that is reached over its
        // provider's link cannot stand still, so there the list says enough.
        if self.provider.abilities().own_end == OwnEnd::ByCallFromInside && !self.is_linked() {
            return seen;
        }
        let mut regions: BTreeMap<&str, Vec<(&Record, String)>> = BTreeMap::new();
        let mut accounts = BTreeSet::new();
        for record in records {
            if let Some(server) = record.server()
                && let Some(id) = &server.provider_id
            {
                accounts.insert(record.account.account_id.as_str());
                let here = regions.entry(&server.region).or_default();
                here.push((record, id.clone()));
            }
        }
        // For one server the exact question costs no more than this one.
        if regions.values().map(Vec::len).sum::<usize>() < 2 {
            return seen;
        }
        let account = async { Ok(self.provider.account_id().await?) };
        match self.in_time(answer, account).await {
            // An answer from another account would be about somebody else's servers.
            Ok(now) if accounts.len() == 1 && accounts.contains(now.as_str()) => {}
            // Every question about one server begins with this one, so none of them would get an answer.
            Err(why) if matches!(why.cause, Cause::RateLimited | Cause::Unreachable) => {
                seen.hears_nothing(records.iter(), &why);
                return seen;
            }
            _ => return seen,
        }
        let looks = regions.into_iter().map(|(region, here)| async move {
            let ids: Vec<_> = here.iter().map(|(_, id)| id.clone()).collect();
            let look = async { Ok(self.provider.look_many(region, &ids).await?) };
            (self.in_time(answer, look).await, here)
        });
        for (found, here) in together(looks.collect()).await {
            match found {
                Ok(found) => {
                    let found = found.into_iter();
                    seen.shown
                        .extend(found.map(|machine| (machine.id.clone(), machine)));
                }
                // A provider that asks to slow down should not hear one more question for each server.
                Err(why) if why.cause == Cause::RateLimited => {
                    seen.hears_nothing(here.iter().map(|(record, _)| *record), &why);
                }
                // Each of them is asked about alone.
                Err(_) => {}
            }
        }
        seen
    }

    /// Whether nothing has to be done or asked about this server: the provider shows exactly the one of the proof,
    /// its start was finished, its end holds what the record says, and that end is not near. The caller holds the
    /// server's lock and has read the record under it.
    pub(crate) fn stands_well(&self, record: &Record, proof: &Proof, machine: &Machine) -> bool {
        let Some(server) = record.server() else {
            return false;
        };
        let is_it = proof.made.as_ref().is_some_and(|made| {
            made.id == machine.id && made.parts == server.parts && made.parts == machine.parts
        });
        let is_ours = machine.tag.as_ref() == Some(&proof.server) && !machine.pending;
        // An extension that stopped halfway leaves the two apart, and then the server is asked which one it holds. A
        // provider keeps an end in steps, and then it is up to one step sooner.
        let holds = server
            .proved_end
            .is_some_and(|end| server.reserved_end.duration_since(end) < self.step());
        self.can_be_well(record) && is_it && is_ours && holds
    }
}
