//! What a person has agreed to once for a folder, so that nobody asks again.

use anyrig_types::cause::Refusal;
use jiff::Timestamp;
use rusqlite::params;

use crate::{Store, failed};

impl Store {
    /// Whether a person let the files of this folder go to the strangers' machines of this provider. An answer
    /// that cannot be read is an error and never a yes.
    pub fn may_go_to_strangers(&self, folder: &str, provider: &str) -> Result<bool, Refusal> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM agreements WHERE folder = ?1 AND provider = ?2)",
                params![folder, provider],
                |row| row.get(0),
            )
            .map_err(|e| failed("could not say what was agreed to", &e))
    }

    /// Keeps such a yes. A second one for the same folder changes nothing.
    pub fn let_go_to_strangers(
        &self,
        folder: &str,
        provider: &str,
        now: Timestamp,
    ) -> Result<(), Refusal> {
        self.connection
            .execute(
                "INSERT INTO agreements (folder, provider, agreed_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (folder, provider) DO NOTHING",
                params![folder, provider, now.as_millisecond()],
            )
            .map_err(|e| failed("could not keep what was agreed to", &e))?;
        Ok(())
    }
}
