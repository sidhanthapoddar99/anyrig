//! Reading records back. A record that cannot be read is never skipped in silence: it may be a server
//! that still bills.

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{RECORD_VERSION, Record},
    server::Account,
};
use rusqlite::{Connection, OptionalExtension};

use crate::failed;

/// A record whose body cannot be read. What is left is enough to find its server and to end it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    /// The ID as it stands in the row, which may be damaged too.
    pub id: String,
    pub owner: String,
    pub open: bool,
    pub account: Account,
    pub provider_id: Option<String>,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Sound(Box<Record>),
    Damaged(Damaged),
}

/// The records of a list, the damaged ones apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    pub sound: Vec<Record>,
    pub damaged: Vec<Damaged>,
}

impl Records {
    /// Refuses when a record cannot be read. Everything that spends money asks this first, because the
    /// cost of the damaged record is missing from every sum.
    pub fn all_sound(self) -> Result<Vec<Record>, Refusal> {
        match self.damaged.first() {
            None => Ok(self.sound),
            Some(damaged) => Err(Refusal::new(
                Cause::RecordDamaged,
                format!("Record {} cannot be read: {}", damaged.id, damaged.why),
                "End its server first. Until then nothing that spends money starts",
            )),
        }
    }
}

const COLUMNS: &str = "id, open, provider, profile, account_id, provider_id, kind, body, owner";

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let id: String = row.get(0)?;
    let (kind, body): (String, String) = (row.get(6)?, row.get(7)?);
    let why = match serde_json::from_str::<Record>(&body) {
        Ok(record) if record.version > RECORD_VERSION => "a newer anyrig wrote it".to_owned(),
        Ok(record) if record.id.as_str() != id || record.kind() != kind => {
            "its body belongs to another record".to_owned()
        }
        Ok(record) => return Ok(Row::Sound(Box::new(record))),
        Err(e) => e.to_string(),
    };
    Ok(Row::Damaged(Damaged {
        id,
        owner: row.get(8)?,
        open: row.get(1)?,
        account: Account {
            provider: row.get(2)?,
            profile: row.get(3)?,
            account_id: row.get(4)?,
        },
        provider_id: row.get(5)?,
        why,
    }))
}

pub(crate) fn get(connection: &Connection, id: &RecordId) -> Result<Option<Row>, Refusal> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM records WHERE id = ?1"),
            [id.as_str()],
            read,
        )
        .optional()
        .map_err(|e| failed("could not be read", &e))
}

pub(crate) fn list(connection: &Connection, only_open: bool) -> Result<Records, Refusal> {
    let which = if only_open { "WHERE open = 1" } else { "" };
    let read_all = || -> rusqlite::Result<Records> {
        let mut query = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM records {which} ORDER BY id"
        ))?;
        let mut records = Records::default();
        for row in query.query_map([], read)? {
            match row? {
                Row::Sound(record) => records.sound.push(*record),
                Row::Damaged(damaged) => records.damaged.push(damaged),
            }
        }
        Ok(records)
    };
    read_all().map_err(|e| failed("could not be read", &e))
}
