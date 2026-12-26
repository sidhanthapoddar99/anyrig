//! What there is to see of a fleet. Both screens and the command line show exactly this.

use anyrig_actions::{Engine, start::How};
use anyrig_base::secrets;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::ServerState};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    agreed::{account_of, sum},
    fleet::{
        Fleet, FleetState, Member, WorkKind,
        pieces::{self, Task, TaskState},
    },
    table,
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
    /// Of the first servers. A server for a lost one may stand in another region that was agreed to.
    pub region: String,
    pub server_type: String,
    pub paid: How,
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
}

/// How many tasks stand where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Tally {
    pub all: u32,
    /// Waiting or running.
    pub left: u32,
    pub done: u32,
    pub failed: u32,
    /// Nobody knows how much of them was done, so they are not repeated by themselves.
    pub lost: u32,
    pub given_up: u32,
    /// They are over, and something of them is only on their server. It stays for that until the fleet's end.
    pub not_here: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct MemberView {
    pub number: u32,
    pub id: RecordId,
    pub name: String,
    pub state: MemberState,
    pub price_per_hour: Usd,
    /// When it ends by itself, once that is proved.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    /// The task that it is at.
    pub task: Option<u32>,
    /// It has results that did not come here, so it stays until the fleet's end.
    pub holds_results: bool,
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
    /// The background job that it is, with all that it printed.
    pub job: Option<RecordId>,
    pub tries: u32,
    pub code: Option<i32>,
    /// Why it is lost, or what its result lacks.
    pub why: Option<String>,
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
                TaskState::Lost => tally.lost += 1,
                TaskState::GivenUp => tally.given_up += 1,
            }
            tally.not_here += u32::from(task.state.is_over() && !task.fetched);
        }
        tally
    }

    /// Whether every task is done. A fleet without tasks has nothing that could be left.
    pub const fn is_good(&self) -> bool {
        self.done == self.all
    }
}

/// The fleets, or only the open ones, newest first. One that cannot be read is named in the refusals.
fn all(engine: &Engine, only_open: bool) -> Result<(Vec<FleetView>, Vec<Refusal>), Refusal> {
    let (fleets, unread) = table::list::<Fleet>(&engine.store, only_open)?;
    let views = fleets.iter().rev().map(|fleet| view(engine, fleet));
    let unread = unread.iter().map(|one| one.refusal("fleet")).collect();
    Ok((views.collect::<Result<_, _>>()?, unread))
}

/// The one that this name or ID means.
pub fn one(engine: &Engine, word: &str) -> Result<FleetView, Refusal> {
    view(engine, &table::find(&engine.store, word)?)
}

fn view(engine: &Engine, fleet: &Fleet) -> Result<FleetView, Refusal> {
    let records = engine.store.list(false)?;
    let asked = engine.store.ends_asked()?;
    let tasks = pieces::tasks(&engine.store, &fleet.id)?;
    let now = engine.now();
    let sum = sum(engine, &fleet.shared())?;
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
    let holds = |id: &RecordId| {
        let mut its = tasks.iter().filter(|task| task.server.as_ref() == Some(id));
        its.any(|task| task.state.is_over() && !task.fetched)
    };
    let member = |one: &Member<'_>| MemberView {
        number: one.group.number,
        id: one.record.id.clone(),
        name: one.record.name.clone(),
        state: state(one),
        price_per_hour: one.server.price_per_hour,
        proved_end: one.server.proved_end,
        task: at(&one.record.id),
        holds_results: holds(&one.record.id),
    };
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let open = members.iter().filter(|one| !one.is_gone());
    let price_per_hour = anyrig_caps::sum(open.map(|one| one.server.price_per_hour))?;
    Ok(FleetView {
        id: fleet.id.clone(),
        name: fleet.name.clone(),
        description: fleet.agreed.description.clone(),
        project: fleet.agreed.project.clone(),
        state: fleet.state,
        why: table::both(fleet.why.as_ref(), fleet.not_ended.as_ref()),
        account: account_of(engine, &fleet.first.pays),
        provider: fleet.first.pays.provider.clone(),
        region: fleet.first.region.clone(),
        server_type: fleet.first.server_type.clone(),
        paid: fleet.first.paid,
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
                words: secrets::hide(&task.words),
                state: task.state,
                server: task.server.clone(),
                job: task.job.clone(),
                tries: task.tries,
                code: task.code,
                why: task.why.clone(),
                ended_at: task.ended_at,
            })
            .collect(),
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
