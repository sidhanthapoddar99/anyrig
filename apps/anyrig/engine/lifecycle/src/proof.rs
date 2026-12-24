//! The proof that this computer started a server: one private file in the home for each of them.
//!
//! A tag can be copied onto any server and a name can be used again, so neither proves anything. The
//! proof is written before the provider is asked. It gets the provider's own ID as soon as that is known,
//! and it stays until the provider has said that this exact server is gone. Without it nothing is ended
//! or changed. It is a file and no row of the database, so that losing the database does not lose the
//! right to end a server.

use anyrig_base::files;
use anyrig_provider_contract::Machine;
use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::LATE,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Lifecycle, not_a_server};

/// A proof with another number is not read, because its fields may mean something else.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Proof {
    version: u32,
    pub(crate) server: RecordId,
    pub(crate) provider: String,
    pub(crate) account_id: String,
    region: String,
    /// These three are for a person who has only this file left.
    profile: String,
    project: Option<String>,
    name: String,
    asked_at: Timestamp,
    /// The end it was asked for with. A server that nobody has seen by then does not come any more.
    pub(crate) asked_end: Timestamp,
    /// What the provider made. Missing until its answer is known.
    pub(crate) made: Option<Made>,
}

/// The provider's own IDs. They are never used twice, so they are what a server is ended by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Made {
    pub(crate) id: String,
    pub(crate) parts: Vec<String>,
    pub(crate) started_at: Timestamp,
}

impl Proof {
    /// The proof for a server that is about to be asked for.
    pub(crate) fn before(record: &Record, now: Timestamp) -> Result<Self, Refusal> {
        let server = record.server().ok_or_else(|| not_a_server(&record.id))?;
        Ok(Self {
            version: VERSION,
            server: record.id.clone(),
            provider: record.account.provider.clone(),
            account_id: record.account.account_id.clone(),
            region: server.region.clone(),
            profile: record.account.profile.clone(),
            project: record.project.clone(),
            name: record.name.clone(),
            asked_at: now,
            asked_end: server.reserved_end,
            made: None,
        })
    }

    /// Whether a server that was found by its tag alone is the one that was asked for. Somebody can copy the
    /// tag with the pending mark, also when ours is gone already. Such a copy starts at another time.
    pub(crate) fn fits(&self, machine: &Machine) -> bool {
        machine.tag.as_ref() == Some(&self.server)
            && machine.pending
            && machine.started_at.duration_since(self.asked_at).abs() <= LATE
    }

    /// Where a person finds the server without anyrig.
    pub(crate) fn place(&self) -> String {
        let made = self.made.as_ref().map(|made| made.id.as_str());
        place(&self.provider, &self.account_id, Some(&self.region), made)
    }
}

/// Such as "aws, account 1234, region us-east-1, server i-1".
fn place(provider: &str, account_id: &str, region: Option<&str>, id: Option<&str>) -> String {
    let region = region.map_or_else(String::new, |region| format!(", region {region}"));
    let id = id.map_or_else(String::new, |id| format!(", server {id}"));
    format!("{provider}, account {account_id}{region}{id}")
}

impl Lifecycle<'_> {
    /// `None` when there is none, or when what is there cannot be read as one.
    pub(crate) fn read_proof(&self, id: &RecordId) -> Result<Option<Proof>, Refusal> {
        let bytes = files::read_private(&self.home.proof(id))?;
        let proof = bytes.and_then(|bytes| serde_json::from_slice::<Proof>(&bytes).ok());
        Ok(proof.filter(|proof| proof.version == VERSION && proof.server == *id))
    }

    pub(crate) fn write_proof(&self, proof: &Proof) -> Result<(), Refusal> {
        let text = serde_json::to_string_pretty(proof)
            .map_err(|e| Refusal::internal(format!("A proof is no JSON: {e}")))?;
        files::write_private(&self.home.proof(&proof.server), text.as_bytes())
    }

    /// Only for a server whose end the provider has confirmed, or that it never started.
    pub(crate) fn remove_proof(&self, id: &RecordId) -> Result<(), Refusal> {
        files::remove(&self.home.proof(id))
    }

    /// Adds what the provider made to the proof.
    pub(crate) fn claim(&self, proof: &mut Proof, machine: &Machine) -> Result<Made, Refusal> {
        let made = Made {
            id: machine.id.clone(),
            parts: machine.parts.clone(),
            started_at: machine.started_at,
        };
        proof.made = Some(made.clone());
        self.write_proof(proof)?;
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

    /// Refuses while there is a proof that no record belongs to. The database was lost then, and nobody can
    /// tell what that server costs. A record is written before its proof and never deleted, so no start that
    /// is at work looks like this.
    pub(crate) fn all_recorded(&self, records: &Records) -> Result<(), Refusal> {
        let is_known = |id: &RecordId| {
            records.sound.iter().any(|record| record.id == *id)
                || records.damaged.iter().any(|one| one.id == id.as_str())
        };
        match self.home.proofs()?.iter().find(|id| !is_known(id)) {
            None => Ok(()),
            Some(id) => Err(not_recorded(id)),
        }
    }
}

/// The refusal for a server that has a proof and no record.
pub(crate) fn not_recorded(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::RecordDamaged,
        format!(
            "anyrig started server {id} here, and the database knows nothing about it, so nobody can tell \
             what it costs"
        ),
        format!("End it by its ID: {id}"),
    )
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
