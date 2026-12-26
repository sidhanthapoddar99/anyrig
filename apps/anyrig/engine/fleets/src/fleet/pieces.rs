//! The tasks of a fleet, in a table of their own. A queue at a provider would need a login on every member, and
//! this one works everywhere.
//!
//! Each task is a background job on one member. Its job's ID is written into the table before the job begins, in the
//! same change that takes the task. So a task never has two jobs at once, whoever looks and wherever a program stops.

use std::borrow::Cow;

use anyrig_base::secrets;
use anyrig_jobs::{Came, Job, JobState};
use anyrig_store::{Change, Store, refused};
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::Timestamp;
use rusqlite::{Connection, Row, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How often a task is handed out in all, when it never began or when a lost one may be repeated. A command that failed
/// and may run again is no such try.
pub(super) const MOST_TRIES: u32 = 3;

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
    /// The background job that it is, or was last.
    pub job: Option<RecordId>,
    pub tries: u32,
    /// How often its command ended with something else than 0.
    pub failures: u32,
    pub code: Option<i32>,
    pub ended_at: Option<Timestamp>,
    /// Whether its output and its files are on this computer.
    pub fetched: bool,
    /// Why it is lost, or what its result lacks.
    pub why: Option<String>,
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
    /// Its server went before anybody saw how it ended, or took its files along. Some of it may have been done, so it is
    /// not repeated unless somebody said that it may.
    Lost,
    /// It never began, or somebody stopped it.
    GivenUp,
}

impl Task {
    pub(super) const fn new(number: u32, words: Vec<String>, member: Option<u32>) -> Self {
        Self {
            number,
            words,
            member,
            state: TaskState::Waiting,
            server: None,
            job: None,
            tries: 0,
            failures: 0,
            code: None,
            ended_at: None,
            fetched: false,
            why: None,
        }
    }

    /// Whether something of it may still change.
    pub(super) const fn is_open(&self) -> bool {
        matches!(self.state, TaskState::Running) || (self.state.is_over() && !self.fetched)
    }

    /// Whether a member at this place could begin it.
    pub(super) fn waits_for(&self, member: u32) -> bool {
        self.state == TaskState::Waiting && self.member.is_none_or(|its| its == member)
    }

    fn waits_again(&mut self) {
        self.state = TaskState::Waiting;
        (self.job, self.code, self.ended_at, self.fetched) = (None, None, None, false);
    }

    pub(super) fn is_over(&mut self, state: TaskState, why: Option<String>, now: Timestamp) {
        self.state = state;
        self.why = why;
        self.ended_at = Some(now);
    }

    /// It never began, so nothing of it was done and it may be handed out again.
    pub(super) fn never_began(&mut self, why: &str, now: Timestamp) {
        if self.tries < MOST_TRIES {
            self.waits_again();
        } else {
            self.is_over(TaskState::GivenUp, None, now);
            self.fetched = true;
        }
        self.why = Some(why.to_owned());
    }

    /// Nobody knows how much of it was done. It is named, and only repeated where somebody said that it may.
    fn is_lost(&mut self, why: &str, how: Again, now: Timestamp) {
        if how.repeats_lost && self.tries < MOST_TRIES {
            self.waits_again();
        } else {
            self.is_over(TaskState::Lost, None, now);
        }
        self.why = Some(why.to_owned());
    }

    /// Takes over what its job came to. `job` is the one of this task, and nothing new begins here.
    pub(super) fn hears(&mut self, job: &Job, how: Again, now: Timestamp) {
        if self.state == TaskState::Running && job.state.is_over() {
            let why = job.why.as_deref();
            match (job.state, job.exit_code) {
                _ if job.never_began && job.state != JobState::Stopped => {
                    self.never_began(why.unwrap_or("it never began"), now);
                    return;
                }
                (JobState::Ended, Some(0)) => {
                    self.is_over(TaskState::Done, None, now);
                    self.code = Some(0);
                }
                (JobState::Ended, Some(code)) => {
                    self.failures += 1;
                    if self.failures <= how.retries {
                        // It ran to its end, so it is no lost try.
                        self.tries = self.tries.saturating_sub(1);
                        self.waits_again();
                        return;
                    }
                    self.is_over(TaskState::Failed, None, now);
                    self.code = Some(code);
                }
                (JobState::Stopped, _) => {
                    self.is_over(TaskState::GivenUp, Some("it was stopped".to_owned()), now);
                }
                _ => {
                    self.is_lost(why.unwrap_or("nobody saw how it ended"), how, now);
                    if self.state == TaskState::Waiting {
                        return;
                    }
                }
            }
        }
        if !self.state.is_over() || self.fetched {
            return;
        }
        let missing = job.pulls.iter().find(|one| one.came == Came::Never);
        if let Some(missing) = missing.filter(|_| self.state == TaskState::Done) {
            let why = missing.why.as_deref().unwrap_or("nobody knows why");
            let why = format!("its files did not come back: {why}");
            if job.is_open() {
                // They are still on its server.
                self.is_over(TaskState::Failed, Some(why), now);
            } else {
                self.is_lost(&why, how, now);
                if self.state == TaskState::Waiting {
                    return;
                }
            }
        }
        // Once its job is closed nothing more comes of it.
        self.fetched = !job.is_open();
    }
}

/// What may run again without another question.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Again {
    /// How often a command that failed.
    pub(super) retries: u32,
    pub(super) repeats_lost: bool,
}

impl TaskState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Lost => "lost",
            Self::GivenUp => "given-up",
        }
    }

    fn of(word: &str) -> Option<Self> {
        let all = [
            Self::Waiting,
            Self::Running,
            Self::Done,
            Self::Failed,
            Self::Lost,
            Self::GivenUp,
        ];
        all.into_iter().find(|one| one.word() == word)
    }

    pub const fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Lost | Self::GivenUp)
    }
}

const COLUMNS: &str =
    "number, words, member, state, server, job, tries, failures, code, ended_at, fetched, why";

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
        job: id(5)?,
        tries: row.get(6)?,
        failures: row.get(7)?,
        code: row.get(8)?,
        ended_at: ended_at.map_err(|_| wrong(9, "a time"))?,
        fetched: row.get(10)?,
        why: row.get(11)?,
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
    // As they were typed only while the task may still begin.
    let is_through = task.state.is_over() && task.fetched;
    let words = if is_through {
        Cow::Owned(secrets::hide(&task.words))
    } else {
        Cow::Borrowed(&task.words)
    };
    let words = serde_json::to_string(&words)
        .map_err(|e| Refusal::internal(format!("A task is no JSON: {e}")))?;
    change
        .tables()
        .execute(
            "INSERT OR REPLACE INTO fleet_tasks (fleet, number, words, member, state, server, job, tries,
                                                 failures, code, ended_at, fetched, why)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                fleet.as_str(),
                task.number,
                words,
                task.member,
                task.state.word(),
                task.server.as_ref().map(RecordId::as_str),
                task.job.as_ref().map(RecordId::as_str),
                task.tries,
                task.failures,
                task.code,
                task.ended_at.map(Timestamp::as_millisecond),
                task.fetched,
                task.why,
            ],
        )
        .map_err(|e| refused("could not keep a task", &e))?;
    Ok(())
}

/// Writes one task as it stands now.
pub(super) fn keep(store: &Store, fleet: &RecordId, task: &Task) -> Result<(), Refusal> {
    store.write(|change| put(change, fleet, task))
}

/// Takes the next task for this member, in one change, so that no task ever has two jobs and no member two tasks.
/// Nothing when the member has one already, when none waits for it, or when the fleet ends.
pub(super) fn hand_out(
    store: &Store,
    fleet: &RecordId,
    (member, server): (u32, &RecordId),
    job: &RecordId,
) -> Result<Option<Task>, Refusal> {
    store.write(|change| {
        if !is_running(change.tables(), fleet)? {
            return Ok(None);
        }
        let all = all_of(change.tables(), fleet)?;
        let is_busy =
            |task: &Task| task.state == TaskState::Running && task.server.as_ref() == Some(server);
        if all.iter().any(is_busy) {
            return Ok(None);
        }
        let Some(mut task) = all.into_iter().find(|task| task.waits_for(member)) else {
            return Ok(None);
        };
        task.state = TaskState::Running;
        task.server = Some(server.clone());
        task.job = Some(job.clone());
        task.tries += 1;
        task.why = None;
        put(change, fleet, &task)?;
        Ok(Some(task))
    })
}

/// Whether the fleet still takes work, as this change sees it. Somebody may have asked for its end meanwhile.
fn is_running(tables: &Connection, fleet: &RecordId) -> Result<bool, Refusal> {
    let state = tables.query_row(
        "SELECT json_extract(body, '$.state') FROM fleets WHERE id = ?1",
        [fleet.as_str()],
        |row| row.get::<_, String>(0),
    );
    let state = state.map_err(|e| refused("could not be read", &e))?;
    Ok(state == "running")
}
