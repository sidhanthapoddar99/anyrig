//! Changes of the database's shape. Each is a numbered step that runs once. SQLite's `user_version`
//! holds the number of the last one.

use anyrig_base::{files, home::Home};
use anyrig_types::cause::{Cause, Refusal};
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::failed;

/// Every step so far, in order. A step that was released is never edited, because some database has
/// already run it.
pub(crate) const STEPS: &[&str] = &[
    include_str!("../migrations/001_records.sql"),
    include_str!("../migrations/002_samples.sql"),
    include_str!("../migrations/003_storage.sql"),
    include_str!("../migrations/004_jobs.sql"),
    include_str!("../migrations/005_fleets.sql"),
    include_str!("../migrations/006_money.sql"),
    include_str!("../migrations/007_catalog.sql"),
    include_str!("../migrations/008_usage.sql"),
    include_str!("../migrations/009_agreements.sql"),
    include_str!("../migrations/010_own_servers.sql"),
    // It fills no earlier place, and until the first release all of these may be numbered anew.
    include_str!("../migrations/011_money.sql"),
];

fn version(connection: &Connection) -> Result<usize, Refusal> {
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| failed("could not be read", &e))?;
    usize::try_from(version).map_err(|_| {
        Refusal::new(
            Cause::Database,
            "The database has no valid version",
            "Put back a copy from the home's backups folder",
        )
    })
}

fn refuse_newer(found: usize, known: usize) -> Result<(), Refusal> {
    if found > known {
        return Err(Refusal::new(
            Cause::DatabaseNewer,
            format!("The database has version {found}, and this anyrig knows only {known}"),
            "Update anyrig: anyrig update",
        ));
    }
    Ok(())
}

pub(crate) fn run(connection: &Connection, home: &Home, steps: &[&str]) -> Result<(), Refusal> {
    refuse_newer(version(connection)?, steps.len())?;
    let set = |name: &str, value: &str| {
        connection
            .pragma_update(None, name, value)
            .map_err(|e| failed("could not be set up", &e))
    };
    if version(connection)? < steps.len() {
        // One program changes the shape. The others wait here, then find it done.
        let _lock = home.setup_lock()?;
        set("journal_mode", "WAL")?;
        let found = version(connection)?;
        refuse_newer(found, steps.len())?;
        if found > 0 && found < steps.len() {
            keep_copy(connection, home, found)?;
        }
        for (index, step) in steps.iter().enumerate().skip(found) {
            apply(connection, index + 1, step)?;
        }
    }
    // What a change takes away is gone from the file too, such as the command of a job once it cannot begin again.
    set("secure_delete", "ON")?;
    // A record must have reached the disk before the provider is asked for a server.
    set("synchronous", "FULL")
}

fn apply(connection: &Connection, number: usize, step: &str) -> Result<(), Refusal> {
    let run = || {
        let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
        transaction.execute_batch(step)?;
        transaction.pragma_update(
            None,
            "user_version",
            i64::try_from(number).unwrap_or(i64::MAX),
        )?;
        transaction.commit()
    };
    run().map_err(|e| failed(&format!("could not be changed to version {number}"), &e))
}

/// Keeps the database as it was. One copy for each version is enough: a second try starts from the same
/// content.
fn keep_copy(connection: &Connection, home: &Home, version: usize) -> Result<(), Refusal> {
    let copy = home.backups().join(format!("anyrig-version-{version}.db"));
    let new = copy.with_extension("new");
    for old in [&new, &copy] {
        if old.exists() {
            std::fs::remove_file(old).map_err(|e| files::refusal(old, "replaced", &e))?;
        }
    }
    connection
        .execute("VACUUM INTO ?1", [new.to_string_lossy()])
        .map_err(|e| failed("could not be copied before its change", &e))?;
    files::make_private(&new)?;
    std::fs::rename(&new, &copy).map_err(|e| files::refusal(&copy, "written", &e))
}
