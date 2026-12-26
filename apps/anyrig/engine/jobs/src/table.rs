//! The jobs and their saves in the database. A row that cannot be read is named and never skipped, because it
//! may be a job that runs.

use std::borrow::Cow;

use anyrig_access::SaveSeen;
use anyrig_base::secrets;
use anyrig_store::{Change, Store, refused};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use schemars::JsonSchema;
use serde::Serialize;

use crate::job::{Job, JobState, VERSION};

/// The jobs of a list, those that cannot be read apart.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub sound: Vec<Job>,
    pub damaged: Vec<DamagedJob>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamagedJob {
    pub id: String,
    pub server: Option<String>,
    pub is_open: bool,
    pub why: String,
}

impl DamagedJob {
    pub fn refusal(&self) -> Refusal {
        Refusal::new(
            Cause::RecordDamaged,
            format!("Job {} cannot be read: {}", self.id, self.why),
            "Its server still ends by itself. Update anyrig if a newer one wrote it: anyrig update",
        )
    }
}

/// One save of a job's work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Save {
    pub number: u64,
    /// `a` or `b` in the bucket, `r` for the results there, or `here`.
    pub place: String,
    pub server: String,
    #[schemars(with = "String")]
    pub made_at: Timestamp,
    pub bytes: u64,
    /// `whole`, `changed` for a whole one whose files were written meanwhile, or why it is none.
    pub state: String,
}

impl Save {
    /// Whether a job can go on from it.
    pub fn is_whole(&self) -> bool {
        matches!(self.state.as_str(), "whole" | "changed")
    }
}

const COLUMNS: &str = "id, server, open, body";

enum Read {
    Sound(Box<Job>),
    Damaged(DamagedJob),
}

fn read(row: &Row<'_>) -> rusqlite::Result<Read> {
    let id: String = row.get(0)?;
    let body: String = row.get(3)?;
    let why = match serde_json::from_str::<Job>(&body) {
        Ok(job) if job.version > VERSION => "a newer anyrig wrote it".to_owned(),
        Ok(job) if job.id.as_str() != id => "its body belongs to another job".to_owned(),
        Ok(job) => return Ok(Read::Sound(Box::new(job))),
        Err(e) => e.to_string(),
    };
    Ok(Read::Damaged(DamagedJob {
        id,
        server: row.get(1)?,
        is_open: row.get(2)?,
        why,
    }))
}

pub(crate) fn list(store: &Store, which: &str) -> Result<Listed, Refusal> {
    list_in(store.tables(), which)
}

fn list_in(tables: &Connection, which: &str) -> Result<Listed, Refusal> {
    let read_all = || -> rusqlite::Result<Listed> {
        let mut query =
            tables.prepare(&format!("SELECT {COLUMNS} FROM jobs {which} ORDER BY id"))?;
        let mut listed = Listed::default();
        for row in query.query_map([], read)? {
            match row? {
                Read::Sound(job) => listed.sound.push(*job),
                Read::Damaged(damaged) => listed.damaged.push(damaged),
            }
        }
        Ok(listed)
    };
    read_all().map_err(|e| refused("could not be read", &e))
}

/// The jobs that may run, or that are not here whole yet.
pub(crate) fn open(store: &Store) -> Result<Listed, Refusal> {
    list(store, "WHERE open = 1")
}

pub(crate) fn get(store: &Store, id: &RecordId) -> Result<Option<Job>, Refusal> {
    let row = store
        .tables()
        .query_row(
            &format!("SELECT {COLUMNS} FROM jobs WHERE id = ?1"),
            [id.as_str()],
            read,
        )
        .optional()
        .map_err(|e| refused("could not be read", &e))?;
    match row {
        None => Ok(None),
        Some(Read::Sound(job)) => Ok(Some(*job)),
        Some(Read::Damaged(damaged)) => Err(damaged.refusal()),
    }
}

pub(crate) fn put(store: &Store, job: &Job) -> Result<(), Refusal> {
    store.write(|change| put_in(change, job))
}

/// The job as it is written down. Its command is kept as it was typed only while the job may have to begin again: after
/// a crash of its beginning, or on another server. From then on no secret of it stands here.
fn as_kept(job: &Job) -> Cow<'_, Job> {
    let may_begin = job.is_open() && (job.state == JobState::Starting || job.again.is_some());
    if may_begin {
        return Cow::Borrowed(job);
    }
    let mut kept = job.clone();
    kept.command = secrets::hide(&job.command);
    Cow::Owned(kept)
}

pub(crate) fn put_in(change: &Change<'_>, job: &Job) -> Result<(), Refusal> {
    let body = serde_json::to_string(&as_kept(job))
        .map_err(|e| Refusal::internal(format!("A job is no JSON: {e}")))?;
    let row = params![
        job.id.as_str(),
        job.owner.as_str(),
        job.server.as_ref().map(RecordId::as_str),
        job.is_open(),
        job.created_at.as_millisecond(),
        job.changed_at.as_millisecond(),
        body,
    ];
    change
        .tables()
        .execute(
            "INSERT INTO jobs (id, owner, server, open, created_at, changed_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET
               server = excluded.server, open = excluded.open, changed_at = excluded.changed_at,
               body = excluded.body",
            row,
        )
        .map_err(|e| refused("could not keep a job", &e))?;
    Ok(())
}

/// Every save that is known, the newest first.
pub(crate) fn saves(store: &Store, job: &RecordId) -> Result<Vec<Save>, Refusal> {
    let read_all = || -> rusqlite::Result<Vec<Save>> {
        let mut query = store.tables().prepare(
            "SELECT number, place, server, made_at, bytes, state FROM saves WHERE job = ?1
             ORDER BY made_at DESC, number DESC",
        )?;
        let save = |row: &Row<'_>| {
            Ok(Save {
                number: u64::try_from(row.get::<_, i64>(0)?).unwrap_or_default(),
                place: row.get(1)?,
                server: row.get(2)?,
                made_at: Timestamp::from_millisecond(row.get(3)?).unwrap_or_default(),
                bytes: u64::try_from(row.get::<_, i64>(4)?).unwrap_or_default(),
                state: row.get(5)?,
            })
        };
        query.query_map([job.as_str()], save)?.collect()
    };
    read_all().map_err(|e| refused("could not be read", &e))
}

/// Writes down what a server said about its saves. The same one twice stays one.
pub(crate) fn keep_saves(
    store: &Store,
    job: &RecordId,
    server: &RecordId,
    seen: &[SaveSeen],
) -> Result<(), Refusal> {
    if seen.is_empty() {
        return Ok(());
    }
    store.write(|change| {
        for one in seen {
            keep_save(change, job, server, one)?;
        }
        Ok(())
    })
}

fn keep_save(
    change: &Change<'_>,
    job: &RecordId,
    server: &RecordId,
    save: &SaveSeen,
) -> Result<(), Refusal> {
    let number = i64::try_from(save.number).unwrap_or(i64::MAX);
    let state = if save.state.is_empty() {
        "it broke off"
    } else {
        &save.state
    };
    change
        .tables()
        .execute(
            "INSERT INTO saves (job, place, number, server, made_at, bytes, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (job, place, number) DO UPDATE SET
               server = excluded.server, made_at = excluded.made_at, bytes = excluded.bytes, state = excluded.state",
            params![
                job.as_str(),
                save.place,
                number.max(1),
                server.as_str(),
                save.made_at.as_millisecond(),
                i64::try_from(save.bytes).unwrap_or(i64::MAX),
                state,
            ],
        )
        .map_err(|e| refused("could not keep a save", &e))?;
    if save.place == "here" {
        return Ok(());
    }
    // A place in a bucket holds one save, so this one was written over every older one.
    change
        .tables()
        .execute(
            "DELETE FROM saves WHERE job = ?1 AND place = ?2 AND number <> ?3 AND made_at <= ?4",
            params![
                job.as_str(),
                save.place,
                number.max(1),
                save.made_at.as_millisecond(),
            ],
        )
        .map_err(|e| refused("could not forget a save", &e))?;
    Ok(())
}

/// Forgets the saves of a job, once they are deleted.
pub(crate) fn forget_saves(store: &Store, job: &RecordId) -> Result<(), Refusal> {
    store.write(|change| {
        change
            .tables()
            .execute(
                "DELETE FROM saves WHERE job = ?1 AND place <> 'r'",
                [job.as_str()],
            )
            .map_err(|e| refused("could not forget a save", &e))?;
        Ok(())
    })
}
