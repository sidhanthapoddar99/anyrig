//! Reading records back. A record that cannot be read is never skipped in silence: it may be a server
//! that still bills.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::Size,
    money::Usd,
    own::OWN,
    record::{RECORD_VERSION, Record},
    server::Account,
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension};

use crate::failed;

/// A record whose body cannot be read. What is left is enough to find its server and to end it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    /// The ID as it stands in the row, which may be damaged too.
    pub id: String,
    /// The word of [`Record::kind`], or one that this version does not know.
    pub kind: String,
    pub owner: String,
    pub open: bool,
    pub account: Account,
    pub provider_id: Option<String>,
    /// The end of time when it cannot be read, so the record never looks too old to count.
    pub changed_at: Timestamp,
    /// A newer anyrig wrote it, so nothing is broken and an update can read it.
    pub is_newer: bool,
    pub why: String,
}

impl Damaged {
    /// Whether it may be a server. A kind that this version does not know may be one.
    pub fn may_be_a_server(&self) -> bool {
        self.may_hold_a_cost() && !matches!(self.kind.as_str(), "reservation" | "kept")
    }

    /// Whether it is a bucket, a snapshot or an image. It has a proof of its own and never ends like a server.
    pub fn is_kept(&self) -> bool {
        self.kind == "kept"
    }

    /// Whether some cost, or money set aside, may be missing with it. Without a statement that can be read, the
    /// cost that it was about is not known again. No provider bills one of the person's own servers, so a damaged
    /// record of one stops no start.
    pub fn may_hold_a_cost(&self) -> bool {
        !matches!(
            self.kind.as_str(),
            "run" | "copy" | "statement" | "own-server"
        )
    }

    /// Whether it is one of the person's own servers. Nobody can end that one, and nobody has to.
    pub fn is_an_own_server(&self) -> bool {
        self.kind == "own-server"
    }

    /// Whether it is an own server, or a run or a copy on one. No rented server hides behind it.
    pub fn is_about_an_own_server(&self) -> bool {
        self.is_an_own_server() || (!self.may_hold_a_cost() && self.account.provider == OWN)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Sound(Box<Record>),
    Damaged(Box<Damaged>),
}

impl Row {
    /// True while something may still run or bill.
    pub fn is_open(&self) -> bool {
        match self {
            Self::Sound(record) => record.is_open(),
            Self::Damaged(damaged) => damaged.open,
        }
    }
}

/// The records of a list, the damaged ones apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    pub sound: Vec<Record>,
    pub damaged: Vec<Damaged>,
    /// How large each kept thing was, oldest first, by its record.
    pub sizes: BTreeMap<RecordId, Vec<Size>>,
    /// What the traffic of its copies cost each bucket, and when, oldest first.
    pub sent: BTreeMap<RecordId, Vec<(Timestamp, Usd)>>,
}

impl Records {
    /// Whether one of them has this ID, readable or not.
    pub fn know(&self, id: &RecordId) -> bool {
        self.sound.iter().any(|record| record.id == *id)
            || self.damaged.iter().any(|one| one.id == id.as_str())
    }
}

const COLUMNS: &str =
    "id, open, provider, profile, account_id, provider_id, kind, body, owner, changed_at";

/// Reads texts as bytes, because one letter that is no letter would otherwise stop the whole list and hide
/// every other server.
fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let bytes = |column: usize| -> rusqlite::Result<_> { Ok(row.get_ref(column)?.as_bytes()?) };
    let text = |column| bytes(column).map(lossy);
    let (id, kind, body) = (text(0)?, text(6)?, bytes(7)?);
    let broken = match serde_json::from_slice::<Record>(body) {
        Ok(record) if record.version > RECORD_VERSION => None,
        Ok(record) if record.id.as_str() != id || record.kind() != kind => {
            Some("its body belongs to another record".to_owned())
        }
        Ok(record) => return Ok(Row::Sound(Box::new(record))),
        // A newer record may hold what this version cannot read at all.
        Err(_) if version(body).is_some_and(|its| its > u64::from(RECORD_VERSION)) => None,
        Err(e) => Some(e.to_string()),
    };
    Ok(Row::Damaged(Box::new(Damaged {
        id,
        kind,
        owner: text(8)?,
        open: row.get(1)?,
        account: Account {
            provider: text(2)?,
            profile: text(3)?,
            account_id: text(4)?,
        },
        provider_id: row.get_ref(5)?.as_bytes_or_null()?.map(lossy),
        changed_at: Timestamp::from_millisecond(row.get(9)?).unwrap_or(Timestamp::MAX),
        is_newer: broken.is_none(),
        why: broken.unwrap_or_else(|| "a newer anyrig wrote it".to_owned()),
    })))
}

/// Every version of a record says it in the same place.
fn version(body: &[u8]) -> Option<u64> {
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    body.get("version")?.as_u64()
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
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

/// The part of a query for every record, or only for those that may still run or bill.
pub(crate) const fn which(only_open: bool) -> &'static str {
    if only_open { "WHERE open = 1" } else { "" }
}

/// The rows that this part of a query takes.
pub(crate) fn list(connection: &Connection, which: &str) -> Result<Records, Refusal> {
    let read_all = || -> rusqlite::Result<Records> {
        let mut query = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM records {which} ORDER BY id"
        ))?;
        let mut records = Records::default();
        for row in query.query_map([], read)? {
            match row? {
                Row::Sound(record) => records.sound.push(*record),
                Row::Damaged(damaged) => records.damaged.push(*damaged),
            }
        }
        Ok(records)
    };
    read_all().map_err(|e| failed("could not be read", &e))
}
