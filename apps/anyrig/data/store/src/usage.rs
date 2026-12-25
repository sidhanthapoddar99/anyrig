//! How busy the servers are: the looks at them, the hours that stay of those, and what each run used.

mod hours;
mod runs;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{Cpu, Filled, GpuLook, Look, Net, Silence},
};
use jiff::Timestamp;
use rusqlite::{Connection, Row, params};

use crate::{Change, Store, failed};

const COLUMNS: &str = "at, up, cpu_busy, cpu_all, cores, memory_used, memory_total, disk_used, disk_total, \
                       received, sent, gpus, gpu_busy, gpu_memory_used, gpu_memory_total";

impl Store {
    /// The looks at this server from that moment on, first to last.
    pub fn looks(&self, server: &RecordId, from: Timestamp) -> Result<Vec<Look>, Refusal> {
        looks(&self.connection, server, from).map_err(|e| failed("could not be read", &e))
    }

    /// The last look at this server.
    pub fn last_look(&self, server: &RecordId) -> Result<Option<Look>, Refusal> {
        let read = || -> rusqlite::Result<Option<Look>> {
            let mut query = self.connection.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM looks WHERE server = ?1 ORDER BY at DESC LIMIT 1"
            ))?;
            query.query_map([server.as_str()], look)?.next().transpose()
        };
        read().map_err(|e| failed("could not be read", &e))
    }

    /// Since when this server gives no answer. Nothing for one that answered the last time.
    pub fn silence(&self, server: &RecordId) -> Result<Option<Silence>, Refusal> {
        silence(&self.connection, server).map_err(|e| failed("could not be read", &e))
    }

    /// Whether anybody ever looked at a server.
    pub fn has_looks(&self) -> Result<bool, Refusal> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM looks) OR EXISTS (SELECT 1 FROM use_hours)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| failed("could not be read", &e))
    }
}

impl Change<'_> {
    /// Keeps a look, and forgets that the server was silent. Two looks in one millisecond are one.
    pub fn add_look(&self, server: &RecordId, look: &Look) -> Result<(), Refusal> {
        let add = || -> rusqlite::Result<()> {
            self.transaction.execute(
                &format!(
                    "INSERT OR REPLACE INTO looks (server, {COLUMNS})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
                ),
                params![
                    server.as_str(),
                    look.at.as_millisecond(),
                    look.up.map(signed),
                    look.cpu.map(|cpu| signed(cpu.busy)),
                    look.cpu.map(|cpu| signed(cpu.all)),
                    look.cores,
                    look.memory.map(|its| signed(its.used)),
                    look.memory.map(|its| signed(its.total)),
                    look.disk.map(|its| signed(its.used)),
                    look.disk.map(|its| signed(its.total)),
                    look.net.map(|net| signed(net.received)),
                    look.net.map(|net| signed(net.sent)),
                    look.gpus.map(|gpus| gpus.count),
                    look.gpus.map(|gpus| gpus.busy),
                    look.gpus.map(|gpus| signed(gpus.memory.used)),
                    look.gpus.map(|gpus| signed(gpus.memory.total)),
                ],
            )?;
            self.transaction
                .execute("DELETE FROM silences WHERE server = ?1", [server.as_str()])?;
            Ok(())
        };
        add().map_err(|e| failed("could not keep a look at a server", &e))
    }

    /// Writes down that a server gave no answer. The first one of a row keeps its moment.
    pub fn no_answer(
        &self,
        server: &RecordId,
        now: Timestamp,
        why: &str,
    ) -> Result<Silence, Refusal> {
        let write = || -> rusqlite::Result<Option<Silence>> {
            self.transaction.execute(
                "INSERT INTO silences (server, since, last, times, why) VALUES (?1, ?2, ?2, 1, ?3)
                 ON CONFLICT (server) DO UPDATE SET
                   last = excluded.last, times = times + 1, why = excluded.why",
                params![server.as_str(), now.as_millisecond(), why],
            )?;
            silence(&self.transaction, server)
        };
        write()
            .map_err(|e| failed("could not keep that a server was silent", &e))?
            .ok_or_else(|| Refusal::internal("A silence was written and is not there"))
    }
}

fn looks(
    connection: &Connection,
    server: &RecordId,
    from: Timestamp,
) -> rusqlite::Result<Vec<Look>> {
    let mut query = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM looks WHERE server = ?1 AND at >= ?2 ORDER BY at"
    ))?;
    let rows = query.query_map(params![server.as_str(), from.as_millisecond()], look)?;
    rows.collect()
}

fn silence(connection: &Connection, server: &RecordId) -> rusqlite::Result<Option<Silence>> {
    let mut query = connection
        .prepare_cached("SELECT since, last, times, why FROM silences WHERE server = ?1")?;
    let read = |row: &Row<'_>| {
        Ok(Silence {
            since: moment(row, 0)?,
            last: moment(row, 1)?,
            times: row.get(2)?,
            why: row.get(3)?,
        })
    };
    query.query_map([server.as_str()], read)?.next().transpose()
}

fn look(row: &Row<'_>) -> rusqlite::Result<Look> {
    let number = |column| -> rusqlite::Result<Option<u64>> {
        Ok(row.get::<_, Option<i64>>(column)?.map(unsigned))
    };
    let filled = |used, total| -> rusqlite::Result<Option<Filled>> {
        Ok(number(used)?
            .zip(number(total)?)
            .map(|(used, total)| Filled { used, total }))
    };
    let gpus = row
        .get::<_, Option<u32>>(11)?
        .zip(row.get::<_, Option<u32>>(12)?)
        .zip(filled(13, 14)?);
    Ok(Look {
        at: moment(row, 0)?,
        up: number(1)?,
        cpu: number(2)?
            .zip(number(3)?)
            .map(|(busy, all)| Cpu { busy, all }),
        cores: row.get(4)?,
        memory: filled(5, 6)?,
        disk: filled(7, 8)?,
        net: number(9)?
            .zip(number(10)?)
            .map(|(received, sent)| Net { received, sent }),
        gpus: gpus.map(|((count, busy), memory)| GpuLook {
            count,
            busy,
            memory,
        }),
    })
}

fn moment(row: &Row<'_>, column: usize) -> rusqlite::Result<Timestamp> {
    let at: i64 = row.get(column)?;
    Timestamp::from_millisecond(at).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Integer, e.into())
    })
}

/// SQLite knows no unsigned number. None of these comes near the limit.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn unsigned(number: i64) -> u64 {
    u64::try_from(number).unwrap_or_default()
}
