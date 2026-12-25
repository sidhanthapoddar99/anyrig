//! One piece of work as a screen shows it, in words that every screen draws as they are.

use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{form::Field, room::Line};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Job {
    /// What the screen made up for it. The same work asked for again with it is this very job.
    pub key: String,
    pub kind: Kind,
    pub state: State,
    /// Such as "Starting demo", and "demo was started" once it is done.
    pub title: String,
    /// The servers that it is about. A start has none until it has written one down.
    pub servers: Vec<RecordId>,
    #[schemars(with = "String")]
    pub began_at: Timestamp,
    #[schemars(with = "Option<String>")]
    pub finished_at: Option<Timestamp>,
    /// All of them from the beginning, so that nothing on a screen moves when one is done.
    pub steps: Vec<Step>,
    /// What else a person should know, such as what an earlier anyrig had left halfway.
    pub notes: Vec<String>,
    /// What came of it, once it is done.
    pub says: Option<String>,
    pub facts: Vec<Fact>,
    pub failure: Option<Failure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Start,
    Extend,
    End,
    /// Making a bucket or a snapshot, or moving a date.
    Keep,
    /// Deleting something that is kept.
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Running,
    /// It was told to stop, and ends what it started.
    Stopping,
    Done,
    /// It was told to stop, and did.
    Stopped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Step {
    pub says: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum StepState {
    ToDo,
    Now,
    Done,
    /// It broke off here.
    NotDone,
}

/// A name and what stands behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
}

/// Why it did not work, and what is left of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Failure {
    pub refusal: Refusal,
    /// The field of the form that has to change, when one helps.
    pub field: Option<Field>,
    pub left: Left,
}

/// Whether something may still run and cost money.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Left {
    /// The servers that may.
    pub may_run: Vec<RecordId>,
    pub says: String,
}

impl State {
    pub const fn is_at_work(self) -> bool {
        matches!(self, Self::Running | Self::Stopping)
    }

    /// What every screen calls it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Running => "at work",
            Self::Stopping => "stopping",
            Self::Done => "done",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

impl Step {
    pub(crate) fn to_do(says: impl Into<String>) -> Self {
        Self {
            says: says.into(),
            state: StepState::ToDo,
        }
    }
}

impl Fact {
    pub fn all(lines: Vec<Line>) -> Vec<Self> {
        let fact = |(name, value)| Self { name, value };
        lines.into_iter().map(fact).collect()
    }
}

impl Left {
    pub(crate) fn nothing(says: impl Into<String>) -> Self {
        Self {
            may_run: Vec::new(),
            says: says.into(),
        }
    }
}
