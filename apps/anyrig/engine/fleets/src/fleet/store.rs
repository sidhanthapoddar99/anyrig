//! The tasks of a fleet, in a table of their own. A queue at a provider would need a login on every member, and
//! this one works everywhere.

use anyrig_store::{Change, Store, refused};
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::Timestamp;
use rusqlite::{Connection, Row, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How often a task is begun again after its server was lost in the middle of it.
pub(crate) const MOST_TRIES: u32 = 3;

/// One task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// From 1.
    pub number: u32,
    pub words: Vec<String>,
    /// The member that it belongs to, when the same command runs once on every member.
    pub member: Option<u32>,
    pub state: TaskState,
    /// The server that has it, or had it last.
    pub server: Option<RecordId>,
    pub(crate) unit: Option<RecordId>,
    pub tries: u32,
    /// How often its command ended with something else than 0.
    pub failures: u32,
    pub code: Option<i32>,
    pub ended_at: Option<Timestamp>,
    /// Whether its output and its files are on this computer.
    pub fetched: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TaskState {
    Waiting,
    Running,
    /// Its command ended with 0.
    Done,
    /// Its command ended with something else, or it left nothing at the path that was to come back.
    Failed,
    /// Its servers were lost too often, or the fleet ended before it was done. Nobody knows whether some of it
    /// was done.
    GivenUp,
}

impl TaskState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::GivenUp => "given-up",
        }
    }

    fn of(word: &str) -> Option<Self> {
        let all = [
            Self::Waiting,
            Self::Running,
            Self::Done,
            Self::Failed,
            Self::GivenUp,
        ];
        all.into_iter().find(|one| one.word() == word)
    }

    pub const fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::GivenUp)
    }
}

const COLUMNS: &str =
    "number, words, member, state, server, unit, tries, failures, code, ended_at, fetched";

fn wrong(column: usize, what: &str) -> rusqlite::Error {
    let what = std::io::Error::other(format!("{what} cannot be read"));
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(what))
}

fn read(row: &Row<'_>) -> rusqlite::Result<Task> {
    let id = |column: usize| -> rusqlite::Result<Option<RecordId>> {
        let text: Option<String> = row.get(column)?;
        text.map(|text| text.parse().map_err(|_| wrong(column, "an ID")))
            .transpose()
    };
    let ended_at: Option<i64> = row.get(9)?;
    let ended_at = ended_at.map(Timestamp::from_millisecond).transpose();
    Ok(Task {
        number: row.get(0)?,
        words: serde_json::from_str(&row.get::<_, String>(1)?)
            .map_err(|_| wrong(1, "the words of a task"))?,
        member: row.get(2)?,
        state: TaskState::of(&row.get::<_, String>(3)?)
            .ok_or_else(|| wrong(3, "the state of a task"))?,
        server: id(4)?,
        unit: id(5)?,
        tries: row.get(6)?,
        failures: row.get(7)?,
        code: row.get(8)?,
        ended_at: ended_at.map_err(|_| wrong(9, "a time"))?,
        fetched: row.get(10)?,
    })
}

fn all_of(connection: &Connection, fleet: &RecordId) -> Result<Vec<Task>, Refusal> {
    let read = || -> rusqlite::Result<Vec<Task>> {
        let mut query = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM fleet_tasks WHERE fleet = ?1 ORDER BY number"
        ))?;
        query.query_map([fleet.as_str()], read)?.collect()
    };
    read().map_err(|e| refused("could not be read", &e))
}

/// Every task of the fleet, by its number.
pub(crate) fn tasks(store: &Store, fleet: &RecordId) -> Result<Vec<Task>, Refusal> {
    all_of(store.tables(), fleet)
}

/// Writes one task, new or changed.
pub(crate) fn put(change: &Change<'_>, fleet: &RecordId, task: &Task) -> Result<(), Refusal> {
    let words = serde_json::to_string(&task.words)
        .map_err(|e| Refusal::internal(format!("A task is no JSON: {e}")))?;
    change
        .tables()
        .execute(
            "INSERT OR REPLACE INTO fleet_tasks (fleet, number, words, member, state, server, unit, tries,
                                                 failures, code, ended_at, fetched)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                fleet.as_str(),
                task.number,
                words,
                task.member,
                task.state.word(),
                task.server.as_ref().map(RecordId::as_str),
                task.unit.as_ref().map(RecordId::as_str),
                task.tries,
                task.failures,
                task.code,
                task.ended_at.map(Timestamp::as_millisecond),
                task.fetched,
            ],
        )
        .map_err(|e| refused("could not keep a task", &e))?;
    Ok(())
}

/// Gives the next tasks to this server, all in one change, so that no task ever runs on two of them at once.
/// `share` are the servers that take work, when each one takes its whole share now, and else nothing. What waits
/// is shared among those of them that have none yet, so the first round leaves no task behind.
pub(crate) fn hand_out(
    store: &Store,
    fleet: &RecordId,
    member: u32,
    server: &RecordId,
    unit: &RecordId,
    share: Option<&[RecordId]>,
) -> Result<Vec<Task>, Refusal> {
    store.write(|change| {
        let mut waiting = all_of(change.tables(), fleet)?;
        let is_idle = |server: &&RecordId| {
            let mut its = waiting
                .iter()
                .filter(|task| task.server.as_ref() == Some(*server));
            !its.any(|task| task.state == TaskState::Running)
        };
        let idle = share.map(|all| all.iter().filter(is_idle).count().max(1));
        waiting.retain(|task| {
            task.state == TaskState::Waiting && task.member.is_none_or(|its| its == member)
        });
        let count = idle.map_or(1, |idle| waiting.len().div_ceil(idle));
        waiting.truncate(count);
        for task in &mut waiting {
            task.state = TaskState::Running;
            task.server = Some(server.clone());
            task.unit = Some(unit.clone());
            task.tries += 1;
            put(change, fleet, task)?;
        }
        Ok(waiting)
    })
}
