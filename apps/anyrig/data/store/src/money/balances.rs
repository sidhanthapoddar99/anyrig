//! What accounts had left, each answer as it was.

use anyrig_types::{cause::Refusal, money::Usd};
use jiff::{Timestamp, civil::Date};
use rusqlite::{OptionalExtension, Row, params, types::Type};

use super::{KeptAmount, Of, moment, parsed, small, unread, whole};
use crate::{Change, Store, failed};

/// One balance or credit at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptBalance {
    /// The provider's own ID of it.
    pub id: String,
    pub name: String,
    /// `usd`, or the name of another unit.
    pub unit: String,
    pub left: KeptAmount,
    pub first: Option<KeptAmount>,
    pub per_hour: Option<KeptAmount>,
    /// What one unit was worth then, where that comes from, and its day.
    pub worth: Option<(Usd, String, Option<Date>)>,
    pub expires: Option<Timestamp>,
    pub only_for: Vec<String>,
    pub read_at: Timestamp,
}

/// One answer. It may hold no balance at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptBalances {
    pub read_at: Timestamp,
    pub all: Vec<KeptBalance>,
}

impl Change<'_> {
    /// Keeps everything that one answer held. An older one stays, because the grants of an account whose
    /// provider names no date are worked out from what it had before.
    pub fn keep_balances(&self, of: Of<'_>, answer: &KeptBalances) -> Result<(), Refusal> {
        let write = || -> rusqlite::Result<()> {
            self.transaction.execute(
                "INSERT INTO balance_answers (provider, profile, account_id, read_at) VALUES (?1, ?2, ?3, ?4)",
                params![of.provider, of.profile, of.account_id, answer.read_at.as_millisecond()],
            )?;
            let id = self.transaction.last_insert_rowid();
            let mut row = self.transaction.prepare(
                "INSERT INTO balance_reads (answer, provider, profile, account_id, read_at, balance_id, name, unit,
                                            left_micros, left_thousandths, first_micros, first_thousandths,
                                            hour_micros, hour_thousandths, worth_micros, worth_from, worth_as_of,
                                            expires_at, only_for)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            )?;
            for one in &answer.all {
                let columns = |amount: &Option<KeptAmount>| {
                    amount
                        .as_ref()
                        .map_or(Ok((None, None)), KeptAmount::columns)
                };
                let left = one.left.columns()?;
                let (first, hour) = (columns(&one.first)?, columns(&one.per_hour)?);
                let each = one.worth.as_ref().map(|(each, _, _)| small(each.micros()));
                let only_for = serde_json::to_string(&one.only_for)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                row.execute(params![
                    id,
                    of.provider,
                    of.profile,
                    of.account_id,
                    one.read_at.as_millisecond(),
                    one.id,
                    one.name,
                    one.unit,
                    left.0,
                    left.1,
                    first.0,
                    first.1,
                    hour.0,
                    hour.1,
                    each.transpose()?,
                    one.worth.as_ref().map(|(_, from, _)| from),
                    one.worth
                        .as_ref()
                        .and_then(|(_, _, day)| day.map(|day| day.to_string())),
                    one.expires.map(Timestamp::as_millisecond),
                    only_for,
                ])?;
            }
            Ok(())
        };
        write().map_err(|e| failed("could not keep a balance", &e))
    }
}

impl Store {
    /// The newest answer about what this account has left, which is the one that came last, whatever the clock said.
    /// Nothing when nobody has asked yet.
    pub fn newest_balances(&self, of: Of<'_>) -> Result<Option<KeptBalances>, Refusal> {
        let read = || -> rusqlite::Result<Option<KeptBalances>> {
            let found = self
                .connection
                .query_row(
                    "SELECT id, read_at FROM balance_answers
                     WHERE provider = ?1 AND profile = ?2 AND account_id = ?3
                     ORDER BY id DESC LIMIT 1",
                    params![of.provider, of.profile, of.account_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?;
            let Some((id, read_at)) = found else {
                return Ok(None);
            };
            let mut query = self
                .connection
                .prepare("SELECT * FROM balance_reads WHERE answer = ?1 ORDER BY id")?;
            let all = query
                .query_map([id], balance)?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Some(KeptBalances {
                read_at: moment(read_at)?,
                all,
            }))
        };
        read().map_err(|e| failed("could not give a balance back", &e))
    }

    /// Everything that this balance ever was, oldest first.
    pub fn balance_history(
        &self,
        of: Of<'_>,
        balance_id: &str,
    ) -> Result<Vec<KeptBalance>, Refusal> {
        let read = || -> rusqlite::Result<Vec<KeptBalance>> {
            let mut query = self.connection.prepare(
                "SELECT * FROM balance_reads
                 WHERE provider = ?1 AND profile = ?2 AND account_id = ?3 AND balance_id = ?4
                 ORDER BY id",
            )?;
            query
                .query_map(
                    params![of.provider, of.profile, of.account_id, balance_id],
                    balance,
                )?
                .collect()
        };
        read().map_err(|e| failed("could not give a balance back", &e))
    }
}

fn balance(row: &Row<'_>) -> rusqlite::Result<KeptBalance> {
    let worth = match whole(row, "worth_micros")? {
        None => None,
        Some(each) => {
            let day: Option<String> = row.get("worth_as_of")?;
            let day = day.as_deref().map(parsed::<Date>).transpose()?;
            Some((Usd::from_micros(each), row.get("worth_from")?, day))
        }
    };
    let (expires, only_for): (Option<i64>, String) = (row.get("expires_at")?, row.get("only_for")?);
    Ok(KeptBalance {
        id: row.get("balance_id")?,
        name: row.get("name")?,
        unit: row.get("unit")?,
        // The table takes no row without one of the two.
        left: KeptAmount::of(row, "left_micros", "left_thousandths")?
            .ok_or(rusqlite::Error::InvalidQuery)?,
        first: KeptAmount::of(row, "first_micros", "first_thousandths")?,
        per_hour: KeptAmount::of(row, "hour_micros", "hour_thousandths")?,
        worth,
        expires: expires.map(moment).transpose()?,
        only_for: serde_json::from_str(&only_for).map_err(|e| unread(Type::Text, e))?,
        read_at: moment(row.get("read_at")?)?,
    })
}
