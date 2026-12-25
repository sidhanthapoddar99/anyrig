//! What each run used, one row for each.

use anyrig_types::{cause::Refusal, id::RecordId, used::RunUse};
use rusqlite::params;

use crate::{Change, Store, failed};

impl Store {
    /// What this run used. Nothing when it was not summed up yet, and nothing when the row cannot be read,
    /// because it can be made again as long as its samples are there.
    pub fn run_use(&self, run: &RecordId) -> Result<Option<RunUse>, Refusal> {
        let read = || -> rusqlite::Result<Option<String>> {
            let mut query = self
                .connection
                .prepare_cached("SELECT body FROM run_use WHERE run = ?1")?;
            query
                .query_map([run.as_str()], |row| row.get(0))?
                .next()
                .transpose()
        };
        let body = read().map_err(|e| failed("could not be read", &e))?;
        Ok(body.and_then(|body| serde_json::from_str(&body).ok()))
    }

    /// What every run used, the newest first.
    pub fn run_uses(&self) -> Result<Vec<RunUse>, Refusal> {
        let read = || -> rusqlite::Result<Vec<String>> {
            let mut query = self
                .connection
                .prepare("SELECT body FROM run_use ORDER BY ended_at DESC")?;
            query.query_map([], |row| row.get(0))?.collect()
        };
        let bodies = read().map_err(|e| failed("could not be read", &e))?;
        let sound = bodies
            .iter()
            .filter_map(|body| serde_json::from_str(body).ok());
        Ok(sound.collect())
    }
}

impl Change<'_> {
    /// Keeps what a run used. The first sum stays, because it was made while everything behind it was there.
    pub fn keep_run_use(&self, used: &RunUse) -> Result<(), Refusal> {
        let body = serde_json::to_string(used)
            .map_err(|e| Refusal::internal(format!("What a run used is no JSON: {e}")))?;
        self.transaction
            .execute(
                "INSERT INTO run_use (run, server, ended_at, body) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (run) DO NOTHING",
                params![
                    used.run.as_str(),
                    used.server.as_str(),
                    used.ended_at.as_millisecond(),
                    body,
                ],
            )
            .map_err(|e| failed("could not keep what a run used", &e))?;
        Ok(())
    }
}
