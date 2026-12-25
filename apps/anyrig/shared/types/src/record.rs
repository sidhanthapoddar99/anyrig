//! What anyrig writes down about everything it does.

use std::collections::BTreeMap;

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    id::{NodeId, RecordId},
    kept::{Kept, KeptState},
    money::Usd,
    own::{OwnServer, Process},
    sample::Sampled,
    server::{Account, LATE, Server, ServerState},
};

/// The version of the record's own shape. An old record must stay readable for ever, so a later version
/// only adds fields that may be missing.
pub const RECORD_VERSION: u32 = 1;

/// One record. Its ID, owner and requester are never empty, because their types refuse an empty text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    pub version: u32,
    pub id: RecordId,
    /// The computer that owns it, and the only one that may change it.
    pub owner: NodeId,
    /// The computer that asked for it.
    pub requester: NodeId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub project: Option<String>,
    pub account: Account,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[schemars(with = "String")]
    pub created_at: Timestamp,
    #[schemars(with = "String")]
    pub changed_at: Timestamp,
    #[serde(flatten)]
    pub body: Body,
}

/// What the record is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "body")]
pub enum Body {
    Server(Server),
    Run(Run),
    Copy(Copy),
    Reservation(Reservation),
    Statement(Statement),
    /// One of the person's own servers. It holds no money and no end.
    OwnServer(OwnServer),
    Kept(Kept),
}

/// One command run on a server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    pub server: RecordId,
    pub command: Vec<String>,
    /// The folder on the server that it ran in. Nothing for the user's home there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// When it ended, or when anyrig lost sight of it.
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    /// Its own code. Nothing while it runs, and nothing when nobody saw how it ended.
    pub exit_code: Option<i32>,
    /// What the samples of its server are, when some were asked for and came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampled: Option<Sampled>,
    /// What an hour on the person's own server cost when it began. Nothing on a rented server, whose cost
    /// stands with the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_per_hour: Option<Usd>,
    /// The process on the server that everything of it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<Process>,
    /// When the server ends it, because somebody gave it a limit. It says nothing about the end of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub ends_at: Option<Timestamp>,
    /// When anyrig lost sight of it on an own server, while it may still have run. It stays open until the server
    /// says that nothing of it is left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub lost_at: Option<Timestamp>,
    /// Why it ended, when it did not end by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_by: Option<EndedBy>,
}

impl Run {
    /// A command that is about to begin.
    pub const fn new(server: RecordId, command: Vec<String>) -> Self {
        Self {
            server,
            command,
            folder: None,
            ended_at: None,
            exit_code: None,
            sampled: None,
            price_per_hour: None,
            process: None,
            ends_at: None,
            lost_at: None,
            ended_by: None,
        }
    }
}

/// What ended a run that did not end by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EndedBy {
    /// The limit that it was given.
    Limit,
    /// Somebody who told it to stop.
    Stop,
    /// The server started again meanwhile.
    Restart,
    /// Nobody saw it. The server said later that nothing of it is left.
    NotSeen,
}

impl EndedBy {
    /// Whether nobody saw the moment of the end. What the record has as its end is then only when somebody found
    /// that out, so no time and no cost comes from it.
    pub const fn was_not_seen(self) -> bool {
        matches!(self, Self::Restart | Self::NotSeen)
    }

    /// Whether somebody saw the moment of the end of a run that is over: it has its code, or a reason that was seen
    /// to come. The record of one whose anyrig died is closed by whoever comes next, maybe hours later, and it has
    /// neither.
    pub const fn is_end_seen(code: Option<i32>, why: Option<Self>) -> bool {
        match why {
            Some(why) => !why.was_not_seen(),
            None => code.is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    Push,
    Pull,
}

/// One copy of files to or from a server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Copy {
    pub server: RecordId,
    pub direction: Direction,
    pub from: String,
    pub to: String,
    /// How many files were copied. Links count too, and folders do not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    pub bytes: Option<u64>,
    /// How it ended. Nothing while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CopyOutcome>,
    /// When it ended, or when anyrig lost sight of it.
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
    /// When its folder on an own server was deleted again. No command runs in it from then on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub cleaned_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CopyOutcome {
    /// All of it arrived and is in its place.
    Whole,
    /// It broke off, and nothing of it is used.
    BrokenOff,
    /// Nobody here saw how it ended.
    NotKnown,
}

/// Money set aside for a server, from before the provider is asked until the server is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reservation {
    pub server: RecordId,
    /// The most the server can cost until its reserved end, and never less than an hour of it.
    pub amount: Usd,
    /// What it did cost. Empty while the server may still bill.
    pub spent: Option<Usd>,
}

/// What a past server did cost, as a person read it at its provider, because anyrig's own record of that is
/// lost or cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Statement {
    /// The record whose cost this is. Its ID may be damaged too, so it is any text.
    pub of: String,
    /// The latest moment that the server can have cost something.
    #[schemars(with = "String")]
    pub until: Timestamp,
    /// Everything that was said, oldest first.
    pub said: Vec<Said>,
}

/// One amount that a person said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Said {
    pub amount: Usd,
    /// Who said it, by their name on the computer.
    pub by: String,
    #[schemars(with = "String")]
    pub at: Timestamp,
}

impl Statement {
    /// The highest one counts, so that no later one ever lowers a cost.
    pub fn amount(&self) -> Option<Usd> {
        self.said.iter().map(|one| one.amount).max()
    }
}

impl Record {
    /// The word in the database's `kind` column.
    pub const fn kind(&self) -> &'static str {
        match self.body {
            Body::Server(_) => "server",
            Body::Run(_) => "run",
            Body::Copy(_) => "copy",
            Body::Reservation(_) => "reservation",
            Body::Statement(_) => "statement",
            Body::OwnServer(_) => "own-server",
            Body::Kept(_) => "kept",
        }
    }

    /// True while something may still run or bill.
    pub fn is_open(&self) -> bool {
        match &self.body {
            Body::Server(server) => server.state != ServerState::Gone,
            Body::Run(run) => run.ended_at.is_none(),
            Body::Copy(copy) => copy.ended_at.is_none(),
            Body::Reservation(reservation) => reservation.spent.is_none(),
            Body::Statement(_) => false,
            Body::OwnServer(own) => own.forgotten_at.is_none(),
            Body::Kept(kept) => kept.state != KeptState::Gone,
        }
    }

    /// Whether nothing is at work on it any more, because its last change is too long ago.
    pub fn is_late(&self, now: Timestamp) -> bool {
        now.duration_since(self.changed_at) > LATE
    }

    /// One of the person's own servers. It is never a rented one, so whatever ends, extends or bills passes it
    /// over by asking for [`Self::server`].
    pub const fn own_server(&self) -> Option<&OwnServer> {
        match &self.body {
            Body::OwnServer(own) => Some(own),
            _ => None,
        }
    }

    /// The rented server of this record.
    pub const fn server(&self) -> Option<&Server> {
        match &self.body {
            Body::Server(server) => Some(server),
            _ => None,
        }
    }

    pub const fn kept(&self) -> Option<&Kept> {
        match &self.body {
            Body::Kept(kept) => Some(kept),
            _ => None,
        }
    }
}
