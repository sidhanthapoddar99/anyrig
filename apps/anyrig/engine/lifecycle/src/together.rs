//! One look at all servers of an account, in place of a question for each.
//!
//! Fifty servers that run as they should are the usual case, and they need no more than this one answer. It only
//! ever says that all is well. Whatever it does not show, and whatever looks different in it, is asked about alone
//! and in full, so an empty or a short answer ends nothing and closes no record.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_base::proof::Proof;
use anyrig_provider_contract::Machine;
use anyrig_types::{
    record::Record,
    server::{LATE, ServerState},
};
use jiff::SignedDuration;

use crate::Lifecycle;

/// What the provider showed, by its own IDs.
#[derive(Debug, Default)]
pub(crate) struct Seen(BTreeMap<String, Machine>);

impl Seen {
    pub(crate) fn of(&self, record: &Record) -> Option<&Machine> {
        self.0.get(record.server()?.provider_id.as_ref()?)
    }
}

impl Lifecycle<'_> {
    /// Whether one look at all servers can say that this one is well: its start was finished, and its end is not
    /// near. The others are settled before that look, because it may have to wait, and an end never does.
    pub(crate) fn can_be_well(&self, record: &Record) -> bool {
        record.server().is_some_and(|server| {
            let left = server.reserved_end.duration_since(self.clock.now());
            server.state == ServerState::Proved && left > LATE
        })
    }

    /// Asks once for each region. What goes wrong here says nothing about any server: each one that is missing is
    /// asked about alone, and whatever is wrong with the login or the network is named there.
    pub(crate) async fn look_at_all(&self, records: &[Record]) -> Seen {
        let mut regions: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut accounts = BTreeSet::new();
        for record in records {
            if let Some(server) = record.server()
                && server.state == ServerState::Proved
                && let Some(id) = &server.provider_id
            {
                accounts.insert(record.account.account_id.as_str());
                regions.entry(&server.region).or_default().push(id.clone());
            }
        }
        // For one server the exact question costs no more than this one.
        if regions.values().map(Vec::len).sum::<usize>() < 2 {
            return Seen::default();
        }
        // An answer from another account would be about somebody else's servers.
        let now = self.provider.account_id().await;
        if accounts.len() != 1 || now.is_err() || now.ok().as_deref() != accounts.first().copied() {
            return Seen::default();
        }
        let mut seen = BTreeMap::new();
        for (region, ids) in regions {
            let found = self.provider.look_many(region, &ids).await;
            for machine in found.unwrap_or_default() {
                seen.insert(machine.id.clone(), machine);
            }
        }
        Seen(seen)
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
        // An extension that stopped halfway leaves the two apart, and then the server is asked which one it holds.
        let holds = server.proved_end.is_some_and(|end| {
            server.reserved_end.duration_since(end) < SignedDuration::from_secs(1)
        });
        self.can_be_well(record) && is_it && is_ours && holds
    }
}
