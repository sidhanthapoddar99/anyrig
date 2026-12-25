//! The credits that a person typed in.

use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::{Timestamp, civil::Date};
use rusqlite::{Row, params};

use super::{KeptAmount, moment, parsed};
use crate::{Change, Store, failed};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnteredCredit {
    pub id: RecordId,
    /// The account's name in the config.
    pub account: String,
    pub name: String,
    /// `usd`, or the name of another unit.
    pub unit: String,
    pub amount: KeptAmount,
    /// Its last day. Nothing is not known, and never means that it lasts for ever.
    pub expires_on: Option<Date>,
    pub entered_at: Timestamp,
    pub removed_at: Option<Timestamp>,
}

impl Change<'_> {
    pub fn enter_credit(&self, credit: &EnteredCredit) -> Result<(), Refusal> {
        let write = || -> rusqlite::Result<usize> {
            let (micros, thousandths) = credit.amount.columns()?;
            self.transaction.execute(
                "INSERT INTO credits_entered (id, account, name, unit, micros, thousandths, expires_on, entered_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    credit.id.as_str(),
                    credit.account,
                    credit.name,
                    credit.unit,
                    micros,
                    thousandths,
                    credit.expires_on.map(|day| day.to_string()),
                    credit.entered_at.as_millisecond(),
                ],
            )
        };
        write()
            .map(drop)
            .map_err(|e| failed("could not keep a credit", &e))
    }

    /// Hides it, and keeps the row. False when no credit has this ID, or when it was removed before.
    pub fn remove_credit(&self, id: &RecordId, now: Timestamp) -> Result<bool, Refusal> {
        self.transaction
            .execute(
                "UPDATE credits_entered SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL",
                params![id.as_str(), now.as_millisecond()],
            )
            .map(|changed| changed > 0)
            .map_err(|e| failed("could not remove a credit", &e))
    }
}

impl Store {
    /// All of them, oldest first, also those that were removed, because until then a part of the use went off them.
    pub fn credits_entered(&self) -> Result<Vec<EnteredCredit>, Refusal> {
        let read = || -> rusqlite::Result<Vec<EnteredCredit>> {
            self.connection
                .prepare("SELECT * FROM credits_entered ORDER BY id")?
                .query_map([], entered)?
                .collect()
        };
        read().map_err(|e| failed("could not give the credits back", &e))
    }
}

fn entered(row: &Row<'_>) -> rusqlite::Result<EnteredCredit> {
    let (id, expires): (String, Option<String>) = (row.get("id")?, row.get("expires_on")?);
    let removed: Option<i64> = row.get("removed_at")?;
    Ok(EnteredCredit {
        id: parsed(&id)?,
        account: row.get("account")?,
        name: row.get("name")?,
        unit: row.get("unit")?,
        amount: KeptAmount::of(row, "micros", "thousandths")?
            .ok_or(rusqlite::Error::InvalidQuery)?,
        expires_on: expires.as_deref().map(parsed).transpose()?,
        entered_at: moment(row.get("entered_at")?)?,
        removed_at: removed.map(moment).transpose()?,
    })
}
