//! The proof that this computer made a bucket, a snapshot or an image: one private file in the home for each.
//!
//! It follows the rules of a server's proof. It is written before the provider is asked, it gets the provider's
//! own ID as soon as that is known, and it stays until the provider has said that this exact thing is gone.
//! Without it nothing is deleted, because a tag, a name or a date on the account can be anybody's.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    record::Record,
    words::clean,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{files, home::Home};

/// A proof with another number is not read, because its fields may mean something else.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptProof {
    version: u32,
    pub kept: RecordId,
    pub what: What,
    pub provider: String,
    pub account_id: String,
    pub region: String,
    /// These three are for a person who has only this file left.
    pub profile: String,
    pub project: Option<String>,
    pub name: String,
    pub asked_at: Timestamp,
    pub delete_on: Timestamp,
    /// What the provider made. Missing until its answer is known.
    pub made: Option<MadeKept>,
}

/// The provider's own IDs. Only these are ever deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeKept {
    pub id: String,
    pub parts: Vec<String>,
    pub made_at: Timestamp,
}

/// What stands in the place of such a proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundKept {
    Missing,
    /// There is a file, and it is no proof of this thing.
    Unreadable,
    Whole(Box<KeptProof>),
}

impl KeptProof {
    /// The proof for something that is about to be asked for. Nothing when the record is of another kind.
    pub fn before(record: &Record, now: Timestamp) -> Option<Self> {
        let kept = record.kept()?;
        Some(Self {
            version: VERSION,
            kept: record.id.clone(),
            what: kept.what,
            provider: record.account.provider.clone(),
            account_id: record.account.account_id.clone(),
            region: kept.region.clone(),
            profile: record.account.profile.clone(),
            project: record.project.clone(),
            name: record.name.clone(),
            asked_at: now,
            delete_on: kept.delete_on,
            made: None,
        })
    }

    pub fn read(home: &Home, id: &RecordId) -> Result<FoundKept, Refusal> {
        let Some(bytes) = files::read_private(&home.kept_proof(id))? else {
            return Ok(FoundKept::Missing);
        };
        let proof = serde_json::from_slice::<Self>(&bytes).ok();
        let proof = proof.filter(|proof| proof.version == VERSION && proof.kept == *id);
        Ok(proof.map_or(FoundKept::Unreadable, |proof| {
            FoundKept::Whole(Box::new(proof))
        }))
    }

    pub fn write(&self, home: &Home) -> Result<(), Refusal> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Refusal::internal(format!("A proof is no JSON: {e}")))?;
        files::write_private(&home.kept_proof(&self.kept), text.as_bytes())
    }

    /// Where a person finds it without anyrig, such as "aws, account 1234, region us-east-1, snapshot snap-1".
    pub fn place(&self) -> String {
        let id = self.made.as_ref().map_or_else(
            || format!("with the tag {}", self.kept),
            |made| made.id.clone(),
        );
        format!(
            "{}, account {}, region {}, {} {id}",
            self.provider,
            self.account_id,
            self.region,
            self.what.word()
        )
    }

    /// The refusal for something that the database knows nothing about.
    pub fn not_recorded(&self) -> Refusal {
        let (id, word) = (&self.kept, self.what.word());
        Refusal::new(
            Cause::RecordDamaged,
            format!(
                "anyrig made {word} {id} here, and the database knows nothing about it, so nobody can tell what \
                 it costs. Its name is {}, and it is at {}",
                clean(&self.name),
                self.place()
            ),
            format!("Delete it by its ID: anyrig {word} rm {id}"),
        )
    }
}

/// The refusal for a proof that says nothing itself, while the database knows nothing about its thing.
pub fn unreadable(home: &Home, id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!(
            "The proof of {id} cannot be read, and the database knows nothing about it: {}",
            home.kept_proof(id).display()
        ),
        format!(
            "Look for the tag {id} among the buckets, snapshots and images in the consoles of your providers, and \
             delete it there. Then delete the file"
        ),
    )
}
