//! What there is to see of a fleet. Both screens and the command line show exactly this.

use std::path::PathBuf;

use anyrig_actions::Engine;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    server::{Capacity, ServerState},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    fleet::{
        Fleet, FleetState, Member, WorkKind,
        store::{self, Task, TaskState},
    },
    kept, money,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FleetView {
    pub id: RecordId,
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    pub state: FleetState,
    /// What holds it up.
    pub why: Option<String>,
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub wanted: u32,
    pub running: u32,
    /// Gone before the end, and nobody asked for that.
    pub lost: u32,
    pub replaced: u32,
    pub replaces: u32,
    pub work: WorkKind,
    pub tasks: Tally,
    /// Nothing when some part of it cannot be told.
    pub cost_so_far: Option<Usd>,
    /// What the members that still run could cost on top until their end.
    pub still_reserved: Usd,
    pub max_usd: Usd,
    /// What the running members cost an hour together.
    pub price_per_hour: Usd,
    #[schemars(with = "String")]
    pub end: Timestamp,
    #[schemars(with = "String")]
    pub created_at: Timestamp,
    pub members: Vec<MemberView>,
    pub task_list: Vec<TaskView>,
    /// The folder here that holds what the tasks printed.
    pub output_folder: Option<PathBuf>,
}

/// How many tasks stand where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Tally {
    pub all: u32,
    /// Waiting or running.
    pub left: u32,
    pub done: u32,
    pub failed: u32,
    pub given_up: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct MemberView {
    pub number: u32,
    pub id: RecordId,
    pub name: String,
    pub state: MemberState,
    /// How many servers this place had, with this one.
    pub attempt: u32,
    pub price_per_hour: Usd,
    /// When it ends by itself, once that is proved.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    /// The task that it is at.
    pub task: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MemberState {
    Starting,
    Running,
    /// Its own end is past, and its provider has not said yet that it is gone.
    PastItsEnd,
    Ending,
    Ended,
    /// It is gone before the fleet's end, and nobody asked for that.
    Lost,
}

impl MemberState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::PastItsEnd => "past its end",
            Self::Ending => "ending",
            Self::Ended => "ended",
            Self::Lost => "lost",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct TaskView {
    pub number: u32,
    pub words: Vec<String>,
    pub state: TaskState,
    pub server: Option<RecordId>,
    pub tries: u32,
    pub code: Option<i32>,
    #[schemars(with = "Option<String>")]
    pub ended_at: Option<Timestamp>,
}

impl Tally {
    fn of(tasks: &[Task]) -> Self {
        let mut tally = Self::default();
        for task in tasks {
            tally.all += 1;
            match task.state {
                TaskState::Waiting | TaskState::Running => tally.left += 1,
                TaskState::Done => tally.done += 1,
                TaskState::Failed => tally.failed += 1,
                TaskState::GivenUp => tally.given_up += 1,
            }
        }
        tally
    }

    /// Whether every task is done. A fleet without tasks has nothing that could be left.
    pub const fn is_good(&self) -> bool {
        self.done == self.all
    }
}

/// The fleets, or only the open ones, newest first. One that cannot be read is named in the refusals.
pub fn all(engine: &Engine, only_open: bool) -> Result<(Vec<FleetView>, Vec<Refusal>), Refusal> {
    let (fleets, unread) = kept::list::<Fleet>(&engine.store, only_open)?;
    let views = fleets.iter().rev().map(|fleet| view(engine, fleet));
    let unread = unread.iter().map(|one| one.refusal("fleet")).collect();
    Ok((views.collect::<Result<_, _>>()?, unread))
}

/// The one that this name or ID means.
pub fn one(engine: &Engine, word: &str) -> Result<FleetView, Refusal> {
    view(engine, &kept::find(&engine.store, word)?)
}

fn view(engine: &Engine, fleet: &Fleet) -> Result<FleetView, Refusal> {
    let records = engine.store.list(false)?;
    let asked = engine.store.ends_asked()?;
    let tasks = store::tasks(&engine.store, &fleet.id)?;
    let now = engine.now();
    let sum = money::sum(engine, &fleet.shared())?;
    let is_lost = |one: &Member<'_>| {
        one.is_gone()
            && one.server.gone_at.is_some_and(|gone| gone < fleet.end)
            && !asked.contains(one.record.id.as_str())
    };
    let members: Vec<_> = fleet.members(&records).into_values().collect();
    let state = |one: &Member<'_>| match one.server.state {
        ServerState::Wanted | ServerState::Pending => MemberState::Starting,
        ServerState::Proved if one.works(now) => MemberState::Running,
        ServerState::Proved => MemberState::PastItsEnd,
        ServerState::Ending => MemberState::Ending,
        ServerState::Gone if is_lost(one) => MemberState::Lost,
        ServerState::Gone => MemberState::Ended,
    };
    let at = |id: &RecordId| {
        let mut its = tasks.iter().filter(|task| task.state == TaskState::Running);
        its.find(|task| task.server.as_ref() == Some(id))
            .map(|task| task.number)
    };
    let member = |one: &Member<'_>| MemberView {
        number: one.number,
        id: one.record.id.clone(),
        name: one.record.name.clone(),
        state: state(one),
        attempt: one.attempt,
        price_per_hour: one.server.price_per_hour,
        proved_end: one.server.proved_end,
        task: at(&one.record.id),
    };
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let open = members.iter().filter(|one| !one.is_gone());
    let price_per_hour = anyrig_caps::sum(open.map(|one| one.server.price_per_hour))?;
    let folder = fleet.folder_here(engine);
    Ok(FleetView {
        id: fleet.id.clone(),
        name: fleet.name.clone(),
        description: fleet.description.clone(),
        project: fleet.project.clone(),
        state: fleet.state,
        why: kept::both(fleet.why.as_ref(), fleet.not_ended.as_ref()),
        account: fleet.account.clone(),
        provider: fleet.provider.clone(),
        region: fleet.region.clone(),
        server_type: fleet.server_type.clone(),
        capacity: fleet.capacity,
        wanted: fleet.wanted,
        running: count(members.iter().filter(|one| one.works(now)).count()),
        lost: count(
            fleet
                .servers(&records)
                .iter()
                .filter(|one| is_lost(one))
                .count(),
        ),
        replaced: fleet.replaced(&records),
        replaces: fleet.replaces,
        work: fleet.work.kind,
        tasks: Tally::of(&tasks),
        cost_so_far: (!sum.is_unsure).then_some(sum.used),
        still_reserved: sum.reserved,
        max_usd: fleet.max_usd,
        price_per_hour,
        end: fleet.end,
        created_at: fleet.created_at,
        members: members.iter().map(member).collect(),
        task_list: tasks
            .iter()
            .map(|task| TaskView {
                number: task.number,
                words: task.words.clone(),
                state: task.state,
                server: task.server.clone(),
                tries: task.tries,
                code: task.code,
                ended_at: task.ended_at,
            })
            .collect(),
        output_folder: folder.exists().then_some(folder),
    })
}

/// The fleets of this computer, as every screen and every program gets them.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Listed {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub fleets: Vec<FleetView>,
    /// The ones that cannot be read. Their servers still end by themselves.
    pub problems: Vec<Refusal>,
}

/// The open ones, or all of them, newest first.
pub fn listed(engine: &Engine, only_open: bool) -> Result<Listed, Refusal> {
    let (fleets, problems) = all(engine, only_open)?;
    Ok(Listed {
        read_at: engine.now(),
        fleets,
        problems,
    })
}

/// One fleet.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Shown {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    pub fleet: FleetView,
}

/// The one that this name or ID means.
pub fn shown(engine: &Engine, word: &str) -> Result<Shown, Refusal> {
    Ok(Shown {
        read_at: engine.now(),
        fleet: one(engine, word)?,
    })
}
