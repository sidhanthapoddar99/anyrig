//! What the proof of a server allows, and when it does not fit what the record or the provider shows.

use anyrig_base::{
    files,
    proof::{Found, Made, Proof, place},
    steps,
};
use anyrig_provider_contract::Machine;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::LATE,
};

use crate::{Lifecycle, not_a_server};

/// Whether a server that was found by its tag alone is the one that was asked for. Somebody can copy the
/// tag with the pending mark, also when ours is gone already. Such a copy starts at another time. A machine
/// without a time is therefore never taken for ours by its tag.
pub(crate) fn fits(proof: &Proof, machine: &Machine) -> bool {
    machine.tag.as_ref() == Some(&proof.server)
        && machine.pending
        && machine
            .started_at
            .is_some_and(|at| at.duration_since(proof.asked_at).abs() <= LATE)
}

impl Lifecycle<'_> {
    /// `None` when there is none, or when what is there cannot be read as one.
    pub(crate) fn read_proof(&self, id: &RecordId) -> Result<Option<Proof>, Refusal> {
        Ok(match Proof::read(self.home, id)? {
            Found::Whole(proof) => Some(*proof),
            Found::Missing | Found::Unreadable => None,
        })
    }

    /// Deletes the server's key and its proof. Only for a server whose end the provider has confirmed, or that
    /// it never started. The proof goes last, so that the next recovery comes back for a key that is left.
    pub(crate) async fn forget(&self, id: &RecordId) -> Result<(), Refusal> {
        let deleted = self.access(id).forget().await.and_then(|()| {
            steps::reached("end.key-deleted");
            files::remove(&self.home.proof(id))
        });
        deleted.map_err(|why| {
            Refusal::new(
                Cause::KeyLeft,
                format!(
                    "Server {id} is gone, and its key is still here: {}",
                    why.message
                ),
                format!("anyrig tries again before the next start. {}", why.fix),
            )
        })
    }

    /// Adds what the provider made to the proof.
    pub(crate) fn claim(&self, proof: &mut Proof, machine: &Machine) -> Result<Made, Refusal> {
        let made = Made {
            id: machine.id.clone(),
            parts: machine.parts.clone(),
            // The time of the question is the earlier one, so the cost is never too low.
            started_at: machine.started_at.unwrap_or(proof.asked_at),
        };
        proof.made = Some(made.clone());
        proof.write(self.home)?;
        Ok(made)
    }

    /// The proof of a record's server. One that names another server than the record does is refused, because
    /// then nobody knows which of the two is ours.
    pub(crate) fn proof_of(&self, record: &Record) -> Result<Option<Proof>, Refusal> {
        let Some(proof) = self.read_proof(&record.id)? else {
            return Ok(None);
        };
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        // The proof is written first, so only the record may lack the provider's ID.
        let made = proof.made.as_ref();
        let same_server = server
            .provider_id
            .as_ref()
            .is_none_or(|id| made.is_some_and(|made| made.id == *id && made.parts == server.parts));
        let same_place = proof.provider == record.account.provider
            && proof.account_id == record.account.account_id
            && proof.region == server.region;
        if same_server && same_place {
            return Ok(Some(proof));
        }
        Err(self.another_server(&proof))
    }

    pub(crate) fn another_server(&self, proof: &Proof) -> Refusal {
        let (id, path) = (&proof.server, self.home.proof(&proof.server));
        Refusal::new(
            Cause::NotOurs,
            format!(
                "The proof of server {id} in {} names another server than its record, so anyrig does not \
                 end or change either",
                path.display()
            ),
            format!(
                "Look for both in the provider's own console: {}",
                proof.place()
            ),
        )
    }

    /// The refusal for a server with no proof.
    pub(crate) fn no_proof(
        &self,
        id: &RecordId,
        account: &anyrig_types::server::Account,
        region: Option<&str>,
        provider_id: Option<&str>,
    ) -> Refusal {
        let place = place(&account.provider, &account.account_id, region, provider_id);
        Refusal::new(
            Cause::NotOurs,
            format!(
                "Nothing on this computer proves that anyrig started server {id}, so it does not end or \
                 change it: {} is missing or cannot be read",
                self.home.proof(id).display()
            ),
            format!("End it in the provider's own console: {place}. Its tag is {id}"),
        )
    }
}

/// The refusal when what the provider shows is not what the proof says: another server carries the tag, or
/// the server with the right ID carries another one.
pub(crate) fn not_certain(proof: &Proof) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!(
            "anyrig cannot prove which server is {}: what the provider shows does not fit its proof",
            proof.server
        ),
        format!(
            "Look at the provider's own console, and end the right one there: {}",
            proof.place()
        ),
    )
}
