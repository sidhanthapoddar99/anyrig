//! Many servers of one kind that work as one, under one limit in dollars and one end.
//!
//! A fleet is a record above its servers and no new kind of server. It is open until every member is gone.
//!
//! - All of it starts as one group, by the start that `anyrig up --count` takes. A server for a lost member takes the
//!   lost one's place in that group.
//! - It never has more servers than somebody agreed to, and never costs more.
//! - Its work is background jobs, one for each task. A task whose server went is named as lost, and it is repeated only
//!   when somebody said that it may.

mod end;
mod look;
mod pieces;
mod plan;
mod replace;
mod view;
mod words;
mod work;

use std::collections::BTreeMap;

use anyrig_actions::{Engine, choose::Kind, frame::Tries};
use anyrig_caps::with_keys;
use anyrig_store::{Records, Shared};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::Record,
    server::{Group, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Agreed,
    table::{self, Thing},
};

pub use end::ask_to_end;
pub use look::{look, start};
pub use pieces::{Task, TaskState};
pub use plan::{Plan, Wanted, begin, plan};
pub use view::{
    FleetView, Listed, MemberState, MemberView, Shown, Tally, TaskView, listed, one, shown,
};
pub use words::PlanView;

/// A number of servers that were asked for together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {
    pub id: RecordId,
    pub name: String,
    pub agreed: Agreed,
    /// The kind of server that the person saw, and that the first ones are.
    pub first: Kind,
    /// Why that one, when anyrig chose it.
    pub reason: Option<String>,
    /// The most that the first ones could cost, as the person saw it.
    pub most_first: Usd,
    pub wanted: u32,
    /// All end when fewer come up at the start.
    pub at_least: u32,
    pub time: SignedDuration,
    /// One end for all, also for a member that comes later. The first ones may end a few seconds after it,
    /// because a start counts its own time.
    pub end: Timestamp,
    /// For everything that the fleet ever costs.
    pub max_usd: Usd,
    /// How many lost members it may replace.
    pub replaces: u32,
    /// How the last starts for a lost member went.
    pub tries: Tries,
    pub state: FleetState,
    /// What holds it up, for people.
    pub why: Option<String>,
    /// Why some of its servers are not gone yet, although it ends.
    pub not_ended: Option<String>,
    pub work: Work,
    pub created_at: Timestamp,
    pub changed_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FleetState {
    /// The first members are being started.
    Starting,
    Running,
    /// No member is replaced any more, and all are being ended.
    Ending,
    /// Every member is gone.
    Gone,
}

impl FleetState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Ending => "ending",
            Self::Gone => "gone",
        }
    }
}

/// What the members do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub kind: WorkKind,
    /// A folder of this computer that goes to every member before its first task.
    pub push: Option<String>,
    /// A path on the server that comes back after each task, and the folder here that takes it.
    pub pull: Option<(String, String)>,
    /// How often a command that failed runs again.
    pub retries: u32,
    /// Whether a task whose server went runs again, although some of it may have been done already.
    pub repeats_lost: bool,
    /// Members without work stay until the fleet's end.
    pub keeps: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WorkKind {
    /// The person or a program works on the members with `exec`.
    #[default]
    None,
    /// The same command once on every member.
    Each,
    /// One line of a file is one task.
    Tasks,
}

impl Thing for Fleet {
    const KIND: &'static str = "fleet";
    const LIST: &'static str = "anyrig fleets";

    fn id(&self) -> &RecordId {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn is_open(&self) -> bool {
        self.state != FleetState::Gone
    }

    fn changed_at(&self) -> Timestamp {
        self.changed_at
    }

    fn limit(&self) -> Option<Shared> {
        Some(self.shared())
    }
}

/// One place in the fleet, and the newest server that was started for it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Member<'a> {
    pub(crate) group: &'a Group,
    pub(crate) record: &'a Record,
    pub(crate) server: &'a Server,
    /// Whether it was one of the first, and took nobody's place.
    is_first: bool,
}

impl Member<'_> {
    /// Whether work may go to it.
    pub(crate) fn works(&self, now: Timestamp) -> bool {
        self.server.state == ServerState::Proved
            && self.server.proved_end.is_some_and(|end| end > now)
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.server.state == ServerState::Gone
    }

    /// Whether nobody can tell yet what became of its start.
    fn is_halfway(&self) -> bool {
        matches!(
            self.server.state,
            ServerState::Wanted | ServerState::Pending
        )
    }
}

impl Fleet {
    /// What the request key of each member begins with.
    fn keys(&self) -> String {
        format!("fleet:{}:", self.id)
    }

    /// The key of the first ones, which are asked for together.
    fn first_key(&self) -> String {
        format!("{}first", self.keys())
    }

    pub(crate) fn shared(&self) -> Shared {
        Shared {
            whose: format!("fleet {}", self.name),
            keys: self.keys(),
            most: self.max_usd,
            since: Some(self.created_at),
        }
    }

    /// Every server that was ever started for this fleet, oldest first.
    pub(crate) fn servers<'a>(&self, records: &'a Records) -> Vec<Member<'a>> {
        let first = self.first_key();
        let read = |record: &'a Record| {
            let server = record.server()?;
            Some(Member {
                group: server.group.as_ref()?,
                record,
                server,
                is_first: server.request.as_ref()?.key == first,
            })
        };
        let mut all: Vec<_> = with_keys(records, self.keys()).filter_map(read).collect();
        all.sort_by_key(|one| (one.record.created_at, &one.record.id));
        all
    }

    /// The newest server of each place.
    pub(crate) fn members<'a>(&self, records: &'a Records) -> BTreeMap<u32, Member<'a>> {
        let all = self.servers(records).into_iter();
        all.map(|one| (one.group.number, one)).collect()
    }

    /// Writes it as this look leaves it. Somebody may have asked for its end meanwhile, and that stands.
    pub(crate) fn save(&mut self, engine: &Engine) -> Result<(), Refusal> {
        let now = engine.now();
        engine.store.write(|change| {
            let there: Self = table::get_in(change, &self.id)?;
            if there.state == FleetState::Ending && self.state != FleetState::Gone {
                self.state = FleetState::Ending;
            }
            self.changed_at = now;
            table::put(change, self)
        })
    }

    /// Whether somebody asked for its end since this look began.
    pub(crate) fn is_ending(&self, engine: &Engine) -> Result<bool, Refusal> {
        Ok(table::get::<Self>(&engine.store, &self.id)?.state == FleetState::Ending)
    }

    /// From here on nothing is started for it, and the next step of this look ends it.
    fn ends_because(&mut self, engine: &Engine, why: Option<String>) -> Result<(), Refusal> {
        self.state = FleetState::Ending;
        self.why = why;
        self.save(engine)
    }
}
