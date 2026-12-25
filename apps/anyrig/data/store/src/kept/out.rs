//! What was sent from each server into buckets, and what the saves of its jobs can still send.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::{Body, Record},
    server::SavesCost,
};
use jiff::SignedDuration;
use rusqlite::{Connection, OptionalExtension, params};

use super::{MOST, number, usd};
use crate::{Change, failed};

/// What was sent from each server into buckets: by copies, and by the saves of jobs.
pub(super) struct Out {
    copied: BTreeMap<String, Usd>,
    saves: BTreeMap<String, SavesCost>,
}

impl Out {
    pub(super) fn read(connection: &Connection) -> Result<Self, Refusal> {
        Ok(Self {
            copied: copied(connection)?,
            saves: saves(connection)?,
        })
    }

    pub(super) fn add_to(&self, record: &mut Record) {
        if let Body::Server(server) = &mut record.body {
            let id = record.id.as_str();
            server.beside.copied = self.copied.get(id).copied().unwrap_or_default();
            server.beside.saves = self.saves.get(id).copied().unwrap_or_default();
        }
    }
}

/// What the copies into buckets have cost each server in traffic. Every one counts from its beginning, because nobody
/// sees how much of a broken one was sent.
pub(super) fn copied(connection: &Connection) -> Result<BTreeMap<String, Usd>, Refusal> {
    let read = || -> rusqlite::Result<Vec<(String, i64)>> {
        let mut query = connection
            .prepare("SELECT server, server_sent FROM kept_copies WHERE server_sent > 0 AND server IS NOT NULL")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    let mut copied = BTreeMap::<String, Usd>::new();
    for (server, sent) in read().map_err(|e| failed("could not be read", &e))? {
        let sum = copied.entry(server).or_default();
        *sum = sum.checked_add(usd(sent)).unwrap_or(MOST);
    }
    Ok(copied)
}

/// The four amounts behind the first column.
fn saves_cost(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavesCost> {
    let amount = |at| row.get(at).map(usd);
    Ok(SavesCost {
        so_far: amount(1)?,
        most: amount(2)?,
        each: amount(3)?,
        per_hour: amount(4)?,
    })
}

/// What the saves of its jobs cost each server.
fn saves(connection: &Connection) -> Result<BTreeMap<String, SavesCost>, Refusal> {
    let read = || -> rusqlite::Result<Vec<(String, SavesCost)>> {
        let mut query = connection.prepare(
            "SELECT server, so_far, most, each, per_hour FROM saves_sent WHERE most > 0",
        )?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, saves_cost(row)?)))?;
        rows.collect()
    };
    let mut saves = BTreeMap::<String, SavesCost>::new();
    for (server, its) in read().map_err(|e| failed("could not be read", &e))? {
        let sum = saves.entry(server).or_default();
        *sum = sum.and(its);
    }
    Ok(saves)
}

impl Change<'_> {
    /// Writes down what the saves of a job cost on their way out of a server, and gives the most that stood there before.
    pub fn put_saves_sent(
        &self,
        server: &RecordId,
        job: &RecordId,
        costs: SavesCost,
    ) -> Result<Usd, Refusal> {
        let both = params![server.as_str(), job.as_str()];
        let write = || -> rusqlite::Result<Option<i64>> {
            let before = "SELECT most FROM saves_sent WHERE server = ?1 AND job = ?2";
            let before = self.transaction.query_row(before, both, |row| row.get(0));
            let before = before.optional()?;
            self.transaction.execute(
                "INSERT INTO saves_sent (server, job, so_far, most, each, per_hour)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (server, job) DO UPDATE SET
                   so_far = excluded.so_far, most = excluded.most,
                   each = excluded.each, per_hour = excluded.per_hour",
                params![
                    server.as_str(),
                    job.as_str(),
                    number(costs.so_far.micros()),
                    number(costs.most.max(costs.so_far).micros()),
                    number(costs.each.micros()),
                    number(costs.per_hour.micros()),
                ],
            )?;
            Ok(before)
        };
        let before = write().map_err(|e| failed("could not keep what the saves cost", &e))?;
        Ok(before.map_or(Usd::ZERO, usd))
    }

    /// The server runs this much longer, so its jobs can save more. The next look at each of them says how much it is
    /// in truth.
    pub fn saves_go_on(&self, server: &RecordId, time: SignedDuration) -> Result<(), Refusal> {
        let write = || -> rusqlite::Result<()> {
            let mut query = self.transaction.prepare(
                "SELECT job, so_far, most, each, per_hour FROM saves_sent WHERE server = ?1 AND each > 0",
            )?;
            let rows =
                query.query_map([server.as_str()], |row| Ok((row.get(0)?, saves_cost(row)?)))?;
            let rows: Vec<(String, SavesCost)> = rows.collect::<Result<_, _>>()?;
            for (job, its) in rows {
                let most = its.most.checked_add(its.grows_by(time)).unwrap_or(MOST);
                self.transaction.execute(
                    "UPDATE saves_sent SET most = ?3 WHERE server = ?1 AND job = ?2",
                    params![server.as_str(), job, number(most.micros())],
                )?;
            }
            Ok(())
        };
        write().map_err(|e| failed("could not keep what the saves can cost", &e))
    }

    /// No job ever began on this server, so nothing was saved from there.
    pub fn forget_saves_sent(&self, server: &RecordId) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "DELETE FROM saves_sent WHERE server = ?1",
                [server.as_str()],
            )
            .map_err(|e| failed("could not forget what the saves cost", &e))?;
        Ok(())
    }
}
