//! The one database: every record anyrig keeps, in SQLite's shared mode, so the service, the terminal
//! UI and the command line can use it at the same time.

mod agreements;
pub mod catalog;
mod fleets;
mod kept;
mod migrate;
pub mod money;
mod own;
mod rows;
mod samples;
mod usage;

use std::{fs::OpenOptions, io, os::unix::fs::OpenOptionsExt, path::Path, time::Duration};

use anyrig_base::{files, home::Home, steps};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use jiff::Timestamp;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};

pub use fleets::{Shared, Starters};
pub use kept::{BucketCopy, KnownFile, Pieces, Sent};
pub use own::refused;
pub use rows::{Damaged, Records, Row};

/// How long a program waits while another one writes. A write takes milliseconds, so a longer wait means
/// that something is stuck.
const WAIT: Duration = Duration::from_secs(10);

pub struct Store {
    connection: Connection,
}

/// A change in progress. All of it is kept, or none of it.
pub struct Change<'a> {
    transaction: Transaction<'a>,
}

fn failed(what: &str, error: &rusqlite::Error) -> Refusal {
    Refusal::new(
        Cause::Database,
        format!("The database {what}: {error}"),
        "Try again. If it stays, put back the newest copy from the home's backups folder. Every rented \
         server still ends by itself",
    )
}

impl Store {
    /// Opens the home's database. It is made on the first use, and brought up to this version's shape.
    pub fn open(home: &Home) -> Result<Self, Refusal> {
        Self::open_with(home, migrate::STEPS)
    }

    /// A store with no record, which nothing outlives. For ending a server by its proof alone, while the real
    /// database cannot be read.
    pub fn empty(home: &Home) -> Result<Self, Refusal> {
        let connection =
            Connection::open_in_memory().map_err(|e| failed("could not be opened", &e))?;
        migrate::run(&connection, home, migrate::STEPS)?;
        Ok(Self { connection })
    }

    fn open_with(home: &Home, steps: &[&str]) -> Result<Self, Refusal> {
        let path = home.database();
        make_file(&path)?;
        let connection = Connection::open(&path).map_err(|e| failed("could not be opened", &e))?;
        connection
            .busy_timeout(WAIT)
            .map_err(|e| failed("could not be set up", &e))?;
        let store = Self { connection };
        migrate::run(&store.connection, home, steps)?;
        Ok(store)
    }

    /// Changes records, whole or not at all. Another program's change waits until this one is done, so
    /// what `change` reads is still true when it writes.
    pub fn write<T>(
        &self,
        change: impl FnOnce(&Change<'_>) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let transaction =
            Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)
                .map_err(|e| failed("could not be changed", &e))?;
        let change_in_progress = Change { transaction };
        let result = change(&change_in_progress)?;
        steps::reached("store.commit");
        change_in_progress
            .transaction
            .commit()
            .map_err(|e| failed("could not keep a change", &e))?;
        Ok(result)
    }

    /// One record, and `None` when there is none with that ID.
    pub fn get(&self, id: &RecordId) -> Result<Option<Row>, Refusal> {
        kept::with_copies(&self.connection, rows::get(&self.connection, id)?)
    }

    /// Every record, or only those that may still run or bill, oldest first.
    pub fn list(&self, only_open: bool) -> Result<Records, Refusal> {
        kept::with_sizes(
            &self.connection,
            rows::list(&self.connection, rows::which(only_open))?,
        )
    }

    /// Every copy to or from a server, oldest first.
    pub fn copies(&self) -> Result<Records, Refusal> {
        rows::list(&self.connection, "WHERE kind = 'copy'")
    }
}

impl Change<'_> {
    /// Writes a record, new or changed.
    pub fn put(&self, record: &Record) -> Result<(), Refusal> {
        let body = serde_json::to_string(record)
            .map_err(|e| Refusal::internal(format!("A record is no JSON: {e}")))?;
        let account = &record.account;
        self.transaction
            .execute(
                "INSERT INTO records (id, kind, owner, requester, open, provider, profile, account_id, provider_id,
                                      created_at, changed_at, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT (id) DO UPDATE SET
                   open = excluded.open, provider_id = excluded.provider_id,
                   changed_at = excluded.changed_at, body = excluded.body",
                params![
                    record.id.as_str(),
                    record.kind(),
                    record.owner.as_str(),
                    record.requester.as_str(),
                    record.is_open(),
                    account.provider,
                    account.profile,
                    account.account_id,
                    record
                        .server()
                        .and_then(|server| server.provider_id.as_deref())
                        .or_else(|| record.kept()?.provider_id.as_deref()),
                    record.created_at.as_millisecond(),
                    record.changed_at.as_millisecond(),
                    body,
                ],
            )
            .map_err(|e| failed("could not keep a record", &e))?;
        Ok(())
    }

    /// One record as this change sees it, and `None` when there is none with that ID.
    pub fn get(&self, id: &RecordId) -> Result<Option<Row>, Refusal> {
        kept::with_copies(&self.transaction, rows::get(&self.transaction, id)?)
    }

    /// Every record as this change sees it.
    pub fn list(&self, only_open: bool) -> Result<Records, Refusal> {
        kept::with_sizes(
            &self.transaction,
            rows::list(&self.transaction, rows::which(only_open))?,
        )
    }

    /// Closes a record whose body cannot be read, once its server is gone. The body stays for a person to
    /// look at.
    pub fn close_damaged(&self, id: &RecordId, now: Timestamp) -> Result<(), Refusal> {
        self.transaction
            .execute(
                "UPDATE records SET open = 0, changed_at = ?2 WHERE id = ?1",
                params![id.as_str(), now.as_millisecond()],
            )
            .map_err(|e| failed("could not close a record", &e))?;
        Ok(())
    }
}

/// Makes an empty file with permissions 600 first, because SQLite would make one that others can read.
/// Its two side files take the permissions of this one.
fn make_file(path: &Path) -> Result<(), Refusal> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(files::FILE_MODE)
        .open(path)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(files::refusal(path, "made", &e)),
    }
}

#[cfg(test)]
mod tests;
