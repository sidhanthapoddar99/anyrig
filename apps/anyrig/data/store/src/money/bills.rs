//! The bills that providers gave, each answer with its lines.

use anyrig_types::{cause::Refusal, id::RecordId, money::Usd};
use jiff::{Timestamp, civil::Date};
use rusqlite::{OptionalExtension, Row, params};

use super::{Of, moment, parsed, small, whole};
use crate::{Change, Store, failed};

/// Whether the provider can tell the lines apart by the tags of anyrig.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptTags {
    Seen,
    /// Only that of the servers, and what a person has to do for the other one.
    SeenOfServers {
        fix: String,
    },
    CannotTell,
    NotSwitchedOn {
        fix: String,
    },
}

impl KeptTags {
    const fn word(&self) -> &'static str {
        match self {
            Self::Seen | Self::SeenOfServers { .. } => "seen",
            Self::CannotTell => "cannot-tell",
            Self::NotSwitchedOn { .. } => "not-switched-on",
        }
    }

    fn fix(&self) -> Option<&str> {
        match self {
            Self::NotSwitchedOn { fix } | Self::SeenOfServers { fix } => Some(fix),
            Self::Seen | Self::CannotTell => None,
        }
    }
}

/// One line. `kind` and `part` are words of the caller's own, because the database knows no provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptLine {
    pub day: Date,
    pub kind: String,
    pub part: String,
    pub tag: Option<RecordId>,
    pub thing: Option<String>,
    pub what: String,
    pub amount: Usd,
}

/// One answer about one month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptBill {
    /// Such as `2026-12`.
    pub month: String,
    /// The time zone in which the provider cuts that month.
    pub zone: String,
    pub read_at: Timestamp,
    pub counted_until: Option<Timestamp>,
    pub is_final: bool,
    pub tags: KeptTags,
    pub lines: Vec<KeptLine>,
}

/// One question about a bill, as it stood before it went out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptQuestion {
    pub month: String,
    pub asked_at: Timestamp,
    pub cost: Usd,
}

impl Change<'_> {
    /// Writes down that a provider is about to be asked. The question costs also when its answer never comes.
    pub fn keep_question(&self, of: Of<'_>, question: &KeptQuestion) -> Result<(), Refusal> {
        let write = || -> rusqlite::Result<usize> {
            self.transaction.execute(
                "INSERT INTO bill_questions (provider, profile, account_id, month, asked_at, cost)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    of.provider,
                    of.profile,
                    of.account_id,
                    question.month,
                    question.asked_at.as_millisecond(),
                    small(question.cost.micros())?,
                ],
            )
        };
        write()
            .map(drop)
            .map_err(|e| failed("could not keep a question", &e))
    }

    /// Keeps an answer with all its lines. An older one of the same month stays.
    pub fn keep_bill(&self, of: Of<'_>, bill: &KeptBill) -> Result<(), Refusal> {
        let write = || -> rusqlite::Result<()> {
            self.transaction.execute(
                "INSERT INTO bill_reads (provider, profile, account_id, month, zone, read_at, counted_until,
                                         is_final, tags, tags_fix)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    of.provider,
                    of.profile,
                    of.account_id,
                    bill.month,
                    bill.zone,
                    bill.read_at.as_millisecond(),
                    bill.counted_until.map(Timestamp::as_millisecond),
                    bill.is_final,
                    bill.tags.word(),
                    bill.tags.fix(),
                ],
            )?;
            let read = self.transaction.last_insert_rowid();
            let mut line = self.transaction.prepare(
                "INSERT INTO bill_lines (read_id, day, kind, part, tag, thing, what, micros)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for one in &bill.lines {
                line.execute(params![
                    read,
                    one.day.to_string(),
                    one.kind,
                    one.part,
                    one.tag.as_ref().map(RecordId::as_str),
                    one.thing,
                    one.what,
                    small(one.amount.micros())?,
                ])?;
            }
            Ok(())
        };
        write().map_err(|e| failed("could not keep a bill", &e))
    }
}

impl Store {
    /// The newest answer about this month, for exactly this account. A login that opens another account by now
    /// has none of the old one's bills. The newest is the one that came last and not the one with the highest
    /// time: a clock that was ahead once would otherwise hide every later answer, and each was paid for.
    pub fn newest_bill(&self, of: Of<'_>, month: &str) -> Result<Option<KeptBill>, Refusal> {
        let read = || -> rusqlite::Result<Option<KeptBill>> {
            let found = self
                .connection
                .query_row(
                    "SELECT * FROM bill_reads
                     WHERE provider = ?1 AND profile = ?2 AND account_id = ?3 AND month = ?4
                     ORDER BY id DESC LIMIT 1",
                    params![of.provider, of.profile, of.account_id, month],
                    |row| Ok((row.get::<_, i64>("id")?, bill(row)?)),
                )
                .optional()?;
            let Some((id, mut bill)) = found else {
                return Ok(None);
            };
            let mut lines = self
                .connection
                .prepare("SELECT * FROM bill_lines WHERE read_id = ?1 ORDER BY rowid")?;
            bill.lines = lines
                .query_map([id], line)?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Some(bill))
        };
        read().map_err(|e| failed("could not give a bill back", &e))
    }

    /// The account that this login opened when it was asked for a bill or a balance the last time. A look at what
    /// is kept asks nobody, so it cannot know better. An answer from after `now` came while the clock was ahead, and
    /// counts only when there is no other.
    pub fn last_account(
        &self,
        provider: &str,
        profile: &str,
        now: Timestamp,
    ) -> Result<Option<String>, Refusal> {
        self.connection
            .query_row(
                "SELECT account_id FROM (
                     SELECT account_id, read_at FROM bill_reads WHERE provider = ?1 AND profile = ?2
                     UNION ALL
                     SELECT account_id, read_at FROM balance_answers WHERE provider = ?1 AND profile = ?2
                 ) ORDER BY read_at > ?3, read_at DESC LIMIT 1",
                params![provider, profile, now.as_millisecond()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| failed("could not name an account", &e))
    }

    /// What all questions about bills cost from `from` until before `to`, also those without an answer.
    pub fn cost_of_asking(&self, from: Timestamp, to: Timestamp) -> Result<Usd, Refusal> {
        self.connection
            .query_row(
                "SELECT COALESCE(SUM(cost), 0) AS all_of_it FROM bill_questions
                 WHERE asked_at >= ?1 AND asked_at < ?2",
                params![from.as_millisecond(), to.as_millisecond()],
                |row| {
                    Ok(Usd::from_micros(
                        whole(row, "all_of_it")?.unwrap_or_default(),
                    ))
                },
            )
            .map_err(|e| failed("could not add up what the questions cost", &e))
    }
}

fn bill(row: &Row<'_>) -> rusqlite::Result<KeptBill> {
    let (tags, fix): (String, Option<String>) = (row.get("tags")?, row.get("tags_fix")?);
    let counted: Option<i64> = row.get("counted_until")?;
    Ok(KeptBill {
        month: row.get("month")?,
        zone: row.get("zone")?,
        read_at: moment(row.get("read_at")?)?,
        counted_until: counted.map(moment).transpose()?,
        is_final: row.get("is_final")?,
        // The table takes no other word.
        tags: match tags.as_str() {
            "seen" => fix.map_or(KeptTags::Seen, |fix| KeptTags::SeenOfServers { fix }),
            "not-switched-on" => KeptTags::NotSwitchedOn {
                fix: fix.unwrap_or_default(),
            },
            _ => KeptTags::CannotTell,
        },
        lines: Vec::new(),
    })
}

fn line(row: &Row<'_>) -> rusqlite::Result<KeptLine> {
    let (day, tag): (String, Option<String>) = (row.get("day")?, row.get("tag")?);
    Ok(KeptLine {
        day: parsed(&day)?,
        kind: row.get("kind")?,
        part: row.get("part")?,
        tag: tag.as_deref().map(parsed).transpose()?,
        thing: row.get("thing")?,
        what: row.get("what")?,
        amount: Usd::from_micros(whole(row, "micros")?.unwrap_or_default()),
    })
}
