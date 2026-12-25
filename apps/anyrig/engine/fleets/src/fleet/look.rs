//! One look at a fleet: the first start, the work handed out, a lost member replaced, and the end.
//!
//! Every program may look, and only one does at a time. Each look goes on from what the records say, so it does
//! not matter which program did the last one, or where it stopped.

use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, steps, stop::Asked};
use anyrig_lifecycle::{SHORTEST, Size};
use anyrig_types::{cause::Refusal, id::RecordId, server::LATE, words::count};

use crate::{
    agreed::Order,
    fleet::{
        Fleet, FleetState, Member, Plan, WorkKind, begin, end,
        pieces::{self, TaskState},
        replace::{may_still_start, replace},
        work,
    },
    table,
};

/// Writes the fleet down as the person agreed to it, and starts its first servers. The lock is held from before the record
/// stands, so no other program begins the start and leaves this one without a word about it.
pub async fn start(engine: &Engine, plan: &Plan, asked: &Asked) -> Result<Fleet, Refusal> {
    let lock = engine.home.lock(plan.fleet.id.as_str());
    let _lock = Lock::take_or_refuse(&lock, "starting this fleet")?;
    let fleet = begin(engine, plan)?;
    looks(engine, &fleet.id, asked).await
}

/// Does what is next for this fleet. Nothing when another program is at work on it. The servers have to be
/// settled before, so that a lost one is known to be gone.
pub async fn look(engine: &Engine, id: &RecordId, asked: &Asked) -> Result<Option<Fleet>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    looks(engine, id, asked).await.map(Some)
}

/// The look itself, for whoever holds the lock.
async fn looks(engine: &Engine, id: &RecordId, asked: &Asked) -> Result<Fleet, Refusal> {
    // Read under the lock, because the program that held it may just have changed it.
    let mut fleet: Fleet = table::get(&engine.store, id)?;
    if fleet.state == FleetState::Starting {
        first_start(engine, &mut fleet, asked).await?;
    }
    if fleet.state == FleetState::Running {
        run(engine, &mut fleet, asked).await?;
    }
    if fleet.state == FleetState::Ending {
        end::finish(engine, &mut fleet).await?;
    }
    steps::reached("fleet.looked");
    Ok(fleet)
}

/// Starts the first members as one group, unless some program has asked for them before. What broke off halfway is
/// ended and not repeated, so there are never more servers than somebody agreed to.
async fn first_start(engine: &Engine, fleet: &mut Fleet, asked: &Asked) -> Result<(), Refusal> {
    let mut why = None;
    if fleet.servers(&engine.store.list(false)?).is_empty() {
        // A program that comes back late gives them only what is left, or they would outlive the fleet.
        let now = engine.now();
        let time = if now.duration_since(fleet.created_at) > LATE {
            fleet.end.duration_since(now)
        } else {
            fleet.time
        };
        if time < SHORTEST {
            let late = "Nobody started it in time, and it would end within the hour";
            return fleet.ends_because(engine, Some(late.to_owned()));
        }
        let what = fleet.shared().whose;
        let order = Order {
            what: &what,
            stop: fleet.gives_up(),
            name: &fleet.name,
            key: fleet.first_key(),
            time,
            // What the person saw. A price that rose since then is refused.
            max_usd: Some(fleet.most_first),
            size: Some(Size {
                count: fleet.wanted,
                at_least: fleet.at_least,
            }),
            place: None,
            shared: Some(fleet.shared()),
            there: Some((fleet.first.clone(), fleet.reason.clone())),
            but: &[],
        };
        match fleet.agreed.start(engine, order, asked).await {
            Ok(started) => {
                let failed = started.failed.into_iter().map(|one| one.why);
                why = failed.chain(started.why_not_all).next();
            }
            Err(not_up) => why = Some(not_up.why),
        }
        steps::reached("fleet.started");
    }
    // Whatever came of it, the records say which of them run.
    let records = engine.store.list(false)?;
    let members = fleet.members(&records);
    let why = why.map(|why| why.message);
    if members.values().any(Member::is_halfway) {
        fleet.why = Some(why.unwrap_or_else(|| {
            "Nobody can tell yet what became of some of its servers".to_owned()
        }));
        return fleet.save(engine);
    }
    if asked.times() > 0 {
        return fleet.ends_because(engine, Some("It was told to stop".to_owned()));
    }
    let now = engine.now();
    let up = members.values().filter(|one| one.works(now)).count();
    if up < fleet.at_least as usize {
        let why = why.unwrap_or_else(|| "its start broke off".to_owned());
        let why = format!(
            "{up} of {} came up, and at least {} are needed: {why}",
            count(fleet.wanted as usize, "server"),
            fleet.at_least
        );
        return fleet.ends_because(engine, Some(why));
    }
    fleet.state = FleetState::Running;
    fleet.why = why;
    fleet.save(engine)
}

async fn run(engine: &Engine, fleet: &mut Fleet, asked: &Asked) -> Result<(), Refusal> {
    let is_past = engine.now() >= fleet.end;
    let mut why = work::look(engine, fleet, asked).await?;
    if is_past {
        end::give_up(engine, fleet, false)?;
    }
    let tasks = pieces::tasks(&engine.store, &fleet.id)?;
    let is_over = tasks
        .iter()
        .all(|task| task.state.is_over() && task.fetched);
    let records = engine.store.list(false)?;
    let is_extended = |one: &Member<'_>| !one.is_gone() && fleet.is_extended(one);
    let is_through = is_over && !fleet.work.keeps && fleet.work.kind != WorkKind::None;
    if is_through && !fleet.members(&records).values().any(is_extended) {
        return fleet.ends_because(engine, None);
    }
    if !is_past
        && asked.times() == 0
        && let Err(refusal) = replace(engine, fleet, &tasks, asked).await
    {
        why = Some(refusal);
    }
    let records = engine.store.list(false)?;
    let members = fleet.members(&records);
    if members.values().all(Member::is_gone) && (is_past || !may_still_start(fleet, &records)) {
        // Nothing is left that could go on with it.
        let waits = tasks.iter().any(|task| task.state == TaskState::Waiting);
        let none = "No server of it was left for the rest of its work".to_owned();
        let why = why.map(|why| why.message);
        return fleet.ends_because(engine, why.or(waits.then_some(none)));
    }
    if is_past && why.is_none() {
        let left = members.values().filter(|one| !one.is_gone()).count();
        fleet.why = Some(format!(
            "Its end is past, and {} is not gone yet. One that somebody extended goes on until its own end",
            count(left, "server")
        ));
        return fleet.save(engine);
    }
    fleet.why = why.map(|why| why.message);
    fleet.save(engine)
}

impl Fleet {
    /// The command that gives it up.
    pub(super) fn gives_up(&self) -> String {
        format!("anyrig fleets end {}", self.id)
    }
}
