//! A server that no ssh reaches: which one it is, its first contact, and its end.
//!
//! Its provider makes the ID of the machine out of the record's ID alone, so the ID says whose it is where a host
//! key would say it elsewhere. The mark on the machine has to agree with that. One whose mark names another record
//! is neither used nor ended.

use anyrig_access::Access;
use anyrig_base::proof::Proof;
use anyrig_provider_contract::{
    Machine,
    link::{Identity, Mark},
};
use anyrig_types::{cause::Refusal, record::Record, server::LATE};

use crate::{Lifecycle, not_a_server, own_end::Made};

impl Lifecycle<'_> {
    /// Whether the provider vouches for which machine is which, because there is no host key.
    pub(crate) fn is_linked(&self) -> bool {
        self.provider.identity() == Identity::ByProvider
    }

    /// Whether a server that was found by its tag alone is the one that was asked for. Somebody can copy the
    /// tag with the pending mark, also when ours is gone already. Such a copy starts at another time. A machine
    /// without a time is therefore never taken for ours by its tag.
    ///
    /// Only where the provider makes the ID out of the record's ID there is nothing to copy: an account has one
    /// machine with an ID at most, and a record's ID is used for one start. Such a machine may lack the time.
    pub(crate) fn fits(&self, proof: &Proof, machine: &Machine) -> bool {
        machine.tag.as_ref() == Some(&proof.server)
            && machine.pending
            && machine.started_at.map_or(self.is_linked(), |at| {
                at.duration_since(proof.asked_at).abs() <= LATE
            })
    }

    /// The first contact with a new machine. It gets the mark of its record and its end, before anything else.
    pub(crate) async fn first_contact(
        &self,
        mark: &Mark,
        provider_id: &str,
    ) -> Result<(), Refusal> {
        let whom = (self.provider, provider_id);
        Access::settle_in(self.home, self.limits, whom, mark)
            .await
            .map(drop)
    }

    /// The way to a server that runs. A program that ends it and was gone is started again by this.
    pub(crate) async fn way_to(&self, made: Made<'_>) -> Result<Access, Refusal> {
        let whom = (self.provider, made.provider_id);
        Access::way_to(self.home, made.id, self.limits, self.clock, whom).await
    }

    /// Takes the word off the machine that its start is not finished.
    pub(crate) async fn mark_over_link(
        &self,
        record: &Record,
        machine: &Machine,
    ) -> Result<(), Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        let made = Made {
            id: &record.id,
            provider_id: &machine.id,
            parts: &machine.parts,
            price: server.price_per_hour,
        };
        let mark = Mark {
            pending: false,
            ..mark(record)?
        };
        self.way_to(made).await?.mark(&mark).await
    }

    /// Whether the machine itself says that it belongs to another record.
    pub(crate) async fn is_anothers(
        &self,
        proof: &Proof,
        provider_id: &str,
    ) -> Result<bool, Refusal> {
        Access::is_anothers(&proof.server, (self.provider, provider_id)).await
    }
}

/// What stands on the machine of this record from its first contact on.
pub(crate) fn mark(record: &Record) -> Result<Mark, Refusal> {
    let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
    Ok(Mark {
        server: record.id.clone(),
        project: record.project.clone(),
        asked_at: record.created_at,
        planned_end: server.reserved_end,
        pending: true,
    })
}
