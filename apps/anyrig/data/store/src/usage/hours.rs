//! What stays of the looks once they are deleted: one row for each hour of a server.

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    look::{HourUse, Level},
};
use jiff::Timestamp;
use rusqlite::{Row, params};

use super::{moment, signed, unsigned};
use crate::{Change, Store, failed};

const COLUMNS: &str = "hour, seconds_seen, idle_seconds, cpu_mean, cpu_most, memory_mean, memory_most, \
                       gpu_seconds, gpu_mean, gpu_most, net_mean, net_most";

impl Store {
    /// The hours of this server from that moment on, first to last. The newest ones are not among them, because
    /// their looks are still there.
    pub fn use_hours(&self, server: &RecordId, from: Timestamp) -> Result<Vec<HourUse>, Refusal> {
        let read = || -> rusqlite::Result<Vec<HourUse>> {
            let mut query = self.connection.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM use_hours WHERE server = ?1 AND hour >= ?2 ORDER BY hour"
            ))?;
            let rows = query.query_map(params![server.as_str(), from.as_millisecond()], hour)?;
            rows.collect()
        };
        read().map_err(|e| failed("could not be read", &e))
    }

    /// Every server that has a look from before this moment.
    pub fn looked_at_before(&self, before: Timestamp) -> Result<Vec<RecordId>, Refusal> {
        let read = || -> rusqlite::Result<Vec<String>> {
            let mut query = self
                .connection
                .prepare("SELECT DISTINCT server FROM looks WHERE at < ?1")?;
            let rows = query.query_map([before.as_millisecond()], |row| row.get(0))?;
            rows.collect()
        };
        let ids = read().map_err(|e| failed("could not be read", &e))?;
        // A row under a name that is no ID was never written by anyrig, and it means no server.
        Ok(ids.iter().filter_map(|id| id.parse().ok()).collect())
    }

    /// When old looks were last put together. Nothing before the first time.
    pub fn thinned_at(&self) -> Result<Option<Timestamp>, Refusal> {
        let read = || -> rusqlite::Result<Option<Timestamp>> {
            let mut query = self.connection.prepare("SELECT at FROM looks_thinned")?;
            query
                .query_map([], |row| moment(row, 0))?
                .next()
                .transpose()
        };
        read().map_err(|e| failed("could not be read", &e))
    }
}

impl Change<'_> {
    /// Keeps the hours of a server. One that is there already stays as it is, because it was made while all its
    /// looks were still there.
    pub fn keep_hours(&self, server: &RecordId, hours: &[HourUse]) -> Result<(), Refusal> {
        let keep = || -> rusqlite::Result<()> {
            let mut insert = self.transaction.prepare(&format!(
                "INSERT INTO use_hours (server, {COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT (server, hour) DO NOTHING"
            ))?;
            for one in hours {
                let mean = |level: Option<Level>| level.map(|its| signed(its.mean));
                let most = |level: Option<Level>| level.map(|its| signed(its.most));
                insert.execute(params![
                    server.as_str(),
                    one.hour.as_millisecond(),
                    one.seconds_seen,
                    one.idle_seconds,
                    mean(one.cpu),
                    most(one.cpu),
                    mean(one.memory),
                    most(one.memory),
                    one.gpu_seconds,
                    mean(one.gpu),
                    most(one.gpu),
                    mean(one.net),
                    most(one.net),
                ])?;
            }
            Ok(())
        };
        keep().map_err(|e| failed("could not keep the hours of a server", &e))
    }

    /// Deletes the looks at a server from before this moment. Its hours have to be kept in the same change.
    pub fn forget_looks(&self, server: &RecordId, before: Timestamp) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "DELETE FROM looks WHERE server = ?1 AND at < ?2",
                params![server.as_str(), before.as_millisecond()],
            )
            .map_err(|e| failed("could not delete old looks", &e))?;
        Ok(())
    }

    pub fn thinned(&self, now: Timestamp) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "INSERT INTO looks_thinned (one, at) VALUES (1, ?1)
                 ON CONFLICT (one) DO UPDATE SET at = excluded.at",
                [now.as_millisecond()],
            )
            .map_err(|e| failed("could not keep when it was tidied", &e))?;
        Ok(())
    }
}

fn hour(row: &Row<'_>) -> rusqlite::Result<HourUse> {
    let level = |mean, most| -> rusqlite::Result<Option<Level>> {
        let mean = row.get::<_, Option<i64>>(mean)?.map(unsigned);
        let most = row.get::<_, Option<i64>>(most)?.map(unsigned);
        Ok(mean.zip(most).map(|(mean, most)| Level { mean, most }))
    };
    Ok(HourUse {
        hour: moment(row, 0)?,
        seconds_seen: row.get(1)?,
        idle_seconds: row.get(2)?,
        cpu: level(3, 4)?,
        memory: level(5, 6)?,
        gpu_seconds: row.get(7)?,
        gpu: level(8, 9)?,
        net: level(10, 11)?,
    })
}
