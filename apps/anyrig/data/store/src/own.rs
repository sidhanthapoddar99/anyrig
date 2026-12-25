//! The way to the tables that belong to one crate each. The records stay with this crate: whoever changes a
//! table of its own together with a record does both in one change.

use std::collections::BTreeSet;

use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, record::Record};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::{Change, Store, failed};

/// One limit in dollars over servers that belong together: the members of a fleet, or the servers of a pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// What the servers belong to, for a sentence, such as "fleet bench".
    pub whose: String,
    /// The request key of each of them begins so.
    pub keys: String,
    pub most: Usd,
    /// It counts everything since then. Without it, it counts the last 24 hours.
    pub since: Option<Timestamp>,
}

fn wrong(column: usize) -> rusqlite::Error {
    let what = std::io::Error::other("a limit cannot be read");
    rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, Box::new(what))
}

/// The limit that this server was started under. Its own request key names it, so whoever changes the server
/// finds it without knowing what a fleet is.
fn shared_by(connection: &Connection, record: &Record) -> Result<Option<Shared>, Refusal> {
    let request = record.server().and_then(|server| server.request.as_ref());
    let Some(request) = request else {
        return Ok(None);
    };
    let read = |row: &Row<'_>| {
        let most = u64::try_from(row.get::<_, i64>(2)?).map_err(|_| wrong(2))?;
        let since: Option<i64> = row.get(3)?;
        let since = since.map(Timestamp::from_millisecond).transpose();
        Ok(Shared {
            whose: row.get(0)?,
            keys: row.get(1)?,
            most: Usd::from_micros(most),
            since: since.map_err(|_| wrong(3))?,
        })
    };
    connection
        .query_row(
            "SELECT kind || ' ' || name, keys, most, since FROM fleets
             WHERE keys IS NOT NULL AND substr(?1, 1, length(keys)) = keys",
            [&request.key],
            read,
        )
        .optional()
        .map_err(|e| failed("could not be read", &e))
}

/// The refusal for a query of a crate's own that failed.
pub fn refused(what: &str, error: &rusqlite::Error) -> Refusal {
    failed(what, error)
}

impl Store {
    /// For reading the tables of one crate. Nothing is written over it, because only a [`Change`] is whole.
    pub const fn tables(&self) -> &Connection {
        &self.connection
    }

    /// The limit that this server shares with others, when it was started under one.
    pub fn shared_by(&self, record: &Record) -> Result<Option<Shared>, Refusal> {
        shared_by(&self.connection, record)
    }

    /// Notes that somebody asked for the end of this server, before the provider is asked. It says later that
    /// the server was ended and not lost.
    pub fn end_was_asked(&self, id: &RecordId, now: Timestamp) -> Result<(), Refusal> {
        self.write(|change| {
            change
                .tables()
                .execute(
                    "INSERT INTO ends_asked (server, at) VALUES (?1, ?2) ON CONFLICT (server) DO NOTHING",
                    params![id.as_str(), now.as_millisecond()],
                )
                .map_err(|e| failed("could not note an end", &e))?;
            Ok(())
        })
    }

    /// The servers whose end somebody asked for.
    pub fn ends_asked(&self) -> Result<BTreeSet<String>, Refusal> {
        let read = || -> rusqlite::Result<BTreeSet<String>> {
            let mut query = self.connection.prepare("SELECT server FROM ends_asked")?;
            query.query_map([], |row| row.get(0))?.collect()
        };
        read().map_err(|e| failed("could not be read", &e))
    }
}

impl Change<'_> {
    /// The tables of one crate, inside this change.
    pub fn tables(&self) -> &Connection {
        &self.transaction
    }

    /// The limit that this server shares with others, as it stands in this change.
    pub fn shared_by(&self, record: &Record) -> Result<Option<Shared>, Refusal> {
        shared_by(&self.transaction, record)
    }
}
