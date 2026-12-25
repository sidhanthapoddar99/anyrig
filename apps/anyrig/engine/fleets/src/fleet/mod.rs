//! Many servers of one kind that work as one, under one limit in dollars and one end.
//!
//! A fleet is a record above its servers and no new kind of server. It is open until every member is gone.

mod end;
mod look;
mod plan;
mod store;
mod view;
mod words;
mod work;

use std::collections::BTreeMap;

use anyrig_caps::with_keys;
use anyrig_config::Project;
use anyrig_store::{Records, Shared};
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::Record,
    server::{Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use anyrig_actions::Engine;

use crate::kept::{self, Thing};

pub use end::ask_to_end;
pub use look::look;
pub use plan::{Plan, Wanted, begin, plan};
pub use store::{Task, TaskState};
pub use view::{
    FleetView, Listed, MemberState, MemberView, Shown, Tally, TaskView, all, listed, one, shown,
};
pub use words::PlanView;

/// The most servers of one fleet, because each one is a login over ssh from this computer.
pub const MOST: u32 = 50;
/// After so many starts in a row that failed, nothing more is tried.
const MOST_FAILED: u32 = 3;

/// A number of servers that were asked for together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {
    pub id: RecordId,
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub profile: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub wanted: u32,
    /// All end when fewer come up at the start.
    pub at_least: u32,
    pub time: SignedDuration,
    /// One end for all, also for a member that comes later. The first ones may end a few seconds after it,
    /// because each start counts its own time.
    pub end: Timestamp,
    /// What a member may cost an hour at the first start, as the person saw it.
    pub price_per_hour: Usd,
    /// For everything that the fleet ever costs.
    pub max_usd: Usd,
    /// How many lost members it may replace.
    pub replaces: u32,
    /// How many starts in a row failed.
    pub failed: u32,
    pub state: FleetState,
    /// What holds it up, for people.
    pub why: Option<String>,
    /// Why some of its servers are not gone yet, although it ends.
    pub not_ended: Option<String>,
    pub work: Work,
    /// The project file that was in force, and the folder in which it was found.
    pub file: Option<Project>,
    pub folder: Option<String>,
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
    /// Each member gets its whole share at the start, so the work goes on without this computer.
    pub is_even: bool,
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
    pub(crate) number: u32,
    /// Which server of this place it is, from 1. A second one replaced the first.
    pub(crate) attempt: u32,
    pub(crate) record: &'a Record,
    pub(crate) server: &'a Server,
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
}

impl Fleet {
    /// What the request key of each member begins with.
    pub(crate) fn keys(&self) -> String {
        format!("fleet:{}:", self.id)
    }

    fn key(&self, number: u32, attempt: u32) -> String {
        format!("{}{number}:{attempt}", self.keys())
    }

    pub(crate) fn shared(&self) -> Shared {
        Shared {
            whose: format!("fleet {}", self.name),
            keys: self.keys(),
            most: self.max_usd,
            since: Some(self.created_at),
        }
    }

    /// Whether somebody asked for its end since this look began.
    pub(crate) fn is_ending(&self, engine: &Engine) -> Result<bool, Refusal> {
        Ok(kept::get::<Self>(&engine.store, &self.id)?.state == FleetState::Ending)
    }

    /// Every server that was ever started for this fleet, oldest first.
    pub(crate) fn servers<'a>(&self, records: &'a Records) -> Vec<Member<'a>> {
        let keys = self.keys();
        let read = |record: &'a Record| {
            let server = record.server()?;
            let rest = server.request.as_ref()?.key.strip_prefix(&keys)?;
            let (number, attempt) = rest.split_once(':')?;
            Some(Member {
                number: number.parse().ok()?,
                attempt: attempt.parse().ok()?,
                record,
                server,
            })
        };
        with_keys(records, self.keys()).filter_map(read).collect()
    }

    /// The newest server of each place.
    pub(crate) fn members<'a>(&self, records: &'a Records) -> BTreeMap<u32, Member<'a>> {
        let mut newest = BTreeMap::new();
        for one in self.servers(records) {
            let its = newest.entry(one.number).or_insert(one);
            if one.attempt > its.attempt {
                *its = one;
            }
        }
        newest
    }

    /// Writes it as this look leaves it. Somebody may have asked for its end meanwhile, and that stands.
    pub(crate) fn save(&mut self, engine: &Engine) -> Result<(), Refusal> {
        let now = engine.now();
        engine.store.write(|change| {
            let there: Self = kept::get_in(change, &self.id)?;
            if there.state == FleetState::Ending && self.state != FleetState::Gone {
                self.state = FleetState::Ending;
            }
            self.changed_at = now;
            kept::put(change, self)
        })
    }
}
