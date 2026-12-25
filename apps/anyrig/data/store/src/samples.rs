//! The samples of a run. They are numbers in columns, because a long run has thousands of them.

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    sample::{Gpu, Sample},
};
use rusqlite::{Connection, params};

use crate::{Change, Store, failed};

const COLUMNS: &str =
    "second, seen, cpu, memory, disk_read, disk_written, received, sent, gpu, gpu_memory";

impl Store {
    /// The samples of this run, first to last.
    pub fn samples(&self, run: &RecordId) -> Result<Vec<Sample>, Refusal> {
        read(&self.connection, run).map_err(|e| failed("could not be read", &e))
    }
}

impl Change<'_> {
    /// Adds samples to those of this run.
    pub fn add_samples(&self, run: &RecordId, samples: &[Sample]) -> Result<(), Refusal> {
        let add = || -> rusqlite::Result<()> {
            let mut insert = self.transaction.prepare(&format!(
                "INSERT INTO samples (run, {COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
            ))?;
            for one in samples {
                insert.execute(params![
                    run.as_str(),
                    one.second,
                    one.seen,
                    one.cpu,
                    signed(one.memory),
                    one.disk_read.map(signed),
                    one.disk_written.map(signed),
                    one.received.map(signed),
                    one.sent.map(signed),
                    one.gpu.map(|gpu| gpu.busy),
                    one.gpu.map(|gpu| signed(gpu.memory)),
                ])?;
            }
            Ok(())
        };
        add().map_err(|e| failed("could not keep the samples of a run", &e))
    }

    /// Removes the samples of this run, for others that take their place.
    pub fn remove_samples(&self, run: &RecordId) -> Result<(), Refusal> {
        self.transaction
            .execute("DELETE FROM samples WHERE run = ?1", [run.as_str()])
            .map_err(|e| failed("could not replace the samples of a run", &e))?;
        Ok(())
    }
}

fn read(connection: &Connection, run: &RecordId) -> rusqlite::Result<Vec<Sample>> {
    let mut query = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM samples WHERE run = ?1 ORDER BY second"
    ))?;
    let rows = query.query_map([run.as_str()], |row| {
        let some = |column| -> rusqlite::Result<Option<u64>> {
            Ok(row.get::<_, Option<i64>>(column)?.map(unsigned))
        };
        let gpu = row
            .get::<_, Option<u32>>(8)?
            .zip(row.get::<_, Option<i64>>(9)?);
        Ok(Sample {
            second: row.get(0)?,
            seen: row.get(1)?,
            cpu: row.get(2)?,
            memory: row.get(3).map(unsigned)?,
            disk_read: some(4)?,
            disk_written: some(5)?,
            received: some(6)?,
            sent: some(7)?,
            gpu: gpu.map(|(busy, memory)| Gpu {
                busy,
                memory: unsigned(memory),
            }),
        })
    })?;
    rows.collect()
}

/// SQLite knows no unsigned number. None of these comes near the limit.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn unsigned(number: i64) -> u64 {
    u64::try_from(number).unwrap_or_default()
}
