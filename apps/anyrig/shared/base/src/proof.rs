//! The proof that this computer started a server: one private file in the home for each of them.
//!
//! A tag can be copied onto any server and a name can be used again, so neither proves anything. The
//! proof is written before the provider is asked. It gets the provider's own ID as soon as that is known,
//! and it stays until the provider has said that this exact server is gone. Without it nothing is ended
//! or changed. It is a file and no row of the database, so that losing the database does not lose the
//! right to end a server.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::clean,
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{files, home::Home};

/// A proof with another number is not read, because its fields may mean something else.
const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    version: u32,
    pub server: RecordId,
    pub provider: String,
    pub account_id: String,
    pub region: String,
    /// These three are for a person who has only this file left.
    pub profile: String,
    pub project: Option<String>,
    pub name: String,
    pub asked_at: Timestamp,
    /// The end it was asked for with. A server that nobody has seen by then does not come any more.
    pub asked_end: Timestamp,
    /// What the provider made. Missing until its answer is known.
    pub made: Option<Made>,
}

/// The provider's own IDs. They are never used twice, so they are what a server is ended by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub id: String,
    pub parts: Vec<String>,
    pub started_at: Timestamp,
}

/// What stands in the place of a server's proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Missing,
    /// There is a file, and it is no proof of this server.
    Unreadable,
    Whole(Box<Proof>),
}

impl Proof {
    /// The proof for a server that is about to be asked for. Nothing when the record is no server.
    pub fn before(record: &Record, now: Timestamp) -> Option<Self> {
        let server = record.server()?;
        Some(Self {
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

    pub fn read(home: &Home, id: &RecordId) -> Result<Found, Refusal> {
        let Some(bytes) = files::read_private(&home.proof(id))? else {
            return Ok(Found::Missing);
        };
        let proof = serde_json::from_slice::<Self>(&bytes).ok();
        let proof = proof.filter(|proof| proof.version == VERSION && proof.server == *id);
        Ok(proof.map_or(Found::Unreadable, |proof| Found::Whole(Box::new(proof))))
    }

    pub fn write(&self, home: &Home) -> Result<(), Refusal> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Refusal::internal(format!("A proof is no JSON: {e}")))?;
        files::write_private(&home.proof(&self.server), text.as_bytes())
    }

    /// Where a person finds the server without anyrig.
    pub fn place(&self) -> String {
        let made = self.made.as_ref().map(|made| made.id.as_str());
        place(&self.provider, &self.account_id, Some(&self.region), made)
    }

    /// The refusal for a server that the database knows nothing about.
    pub fn not_recorded(&self) -> Refusal {
        let id = &self.server;
        Refusal::new(
            Cause::RecordDamaged,
            format!(
                "anyrig started server {id} here, and the database knows nothing about it, so nobody can \
                 tell what it costs. Its name is {}, and it is at {}",
                clean(&self.name),
                self.place()
            ),
            format!("End it by its ID: anyrig down {id}"),
        )
    }
}

/// The refusal for a proof that says nothing itself, while the database knows nothing about its server.
pub fn unreadable(home: &Home, id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::NotOurs,
        format!(
            "The proof of server {id} cannot be read, and the database knows nothing about it: {}",
            home.proof(id).display()
        ),
        format!(
            "Look for the tag {id} in the consoles of your providers and end that server. Then delete the file"
        ),
    )
}

/// Such as "aws, account 1234, region us-east-1, server i-1".
pub fn place(provider: &str, account_id: &str, region: Option<&str>, id: Option<&str>) -> String {
    let region = region.map_or_else(String::new, |region| format!(", region {region}"));
    let id = id.map_or_else(String::new, |id| format!(", server {id}"));
    format!("{provider}, account {account_id}{region}{id}")
}
