//! One look at a fleet: the first starts, a lost member replaced, the work handed out, and the end.
//!
//! Every program may look, and only one does at a time. Each look goes on from what the records say, so it does
//! not matter which program did the last one, or where it stopped.

use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, steps};
use anyrig_lifecycle::SHORTEST;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    server::LATE,
    words::count,
};

use crate::{
    fleet::{Fleet, FleetState, MOST_FAILED, WorkKind, end, store, store::TaskState, work},
    kept,
    many::{self, Order, Stops, all_read, config_of},
};

/// Does what is next for this fleet. Nothing when another program is at work on it. The servers have to be
/// settled before, so that a lost one is known to be gone.
pub async fn look(engine: &Engine, id: &RecordId, stops: &Stops) -> Result<Option<Fleet>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    // Read under the lock, because the program that held it may just have changed it.
    let mut fleet: Fleet = kept::get(&engine.store, id)?;
    if fleet.state == FleetState::Starting {
        first_starts(engine, &mut fleet, stops).await?;
    }
    if fleet.state == FleetState::Running {
        run(engine, &mut fleet, stops).await?;
    }
    if fleet.state == FleetState::Ending {
        end::finish(engine, &mut fleet).await?;
    }
    Ok(Some(fleet))
}

/// Starts each member that no program has tried yet. A start that broke off halfway has a record already, and
/// is ended and not repeated, so there are never more servers than were agreed to.
async fn first_starts(engine: &Engine, fleet: &mut Fleet, stops: &Stops) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let tried = fleet.members(&records);
    let missing: Vec<u32> = (1..=fleet.wanted)
        .filter(|number| !tried.contains_key(number))
        .collect();
    let config = config_of(engine, fleet.file.as_ref(), fleet.folder.as_deref());
    let config = match config {
        Ok(config) => config,
        Err(why) => return ends_because(engine, fleet, why.message),
    };
    // A program that comes back late gives the rest only what is left, or they would outlive the fleet.
    let now = engine.now();
    let time = if now.duration_since(fleet.created_at) > LATE {
        fleet.end.duration_since(now)
    } else {
        fleet.time
    };
    // What the person saw for one member. A price that rose since then is refused.
    let most = fleet.price_per_hour.per_hour_for(fleet.time);
    let requests: Vec<_> = missing
        .iter()
        .map(|number| fleet.request(*number, 1, time, most))
        .collect();
    let shared = fleet.shared();
    let order = Order {
        provider: &fleet.provider,
        profile: &fleet.profile,
        config: &config,
        shared: Some(&shared),
        goes_on: &|| fleet.is_ending(engine).map(|is_ending| !is_ending),
    };
    let results = many::start(engine, &order, &requests, stops).await?;
    steps::reached("fleet.started");
    if fleet.is_ending(engine)? {
        let why = "Its end was asked for while it started".to_owned();
        return ends_because(engine, fleet, why);
    }
    let failed: Vec<_> = results.into_iter().filter_map(Result::err).collect();
    let records = engine.store.list(false)?;
    let now = engine.now();
    let members = fleet.members(&records);
    let up = members.values().filter(|one| one.works(now)).count();
    if stops.is_asked() {
        return ends_because(engine, fleet, "It was told to stop".to_owned());
    }
    let first = failed.first().map(|why| why.message.clone());
    if up < fleet.at_least as usize {
        let why = first.unwrap_or_else(|| "some of them are gone again".to_owned());
        let why = format!(
            "{up} of {} came up, and at least {} are needed: {why}",
            count(fleet.wanted as usize, "server"),
            fleet.at_least
        );
        return ends_because(engine, fleet, why);
    }
    fleet.state = FleetState::Running;
    fleet.why = first;
    fleet.save(engine)
}

fn ends_because(engine: &Engine, fleet: &mut Fleet, why: String) -> Result<(), Refusal> {
    fleet.state = FleetState::Ending;
    fleet.why = Some(why);
    fleet.save(engine)
}

async fn run(engine: &Engine, fleet: &mut Fleet, stops: &Stops) -> Result<(), Refusal> {
    let mut why = work::look(engine, fleet).await?;
    let tasks = store::tasks(&engine.store, &fleet.id)?;
    let is_over = tasks
        .iter()
        .all(|task| task.state.is_over() && task.fetched);
    let has_work = fleet.work.kind != WorkKind::None;
    if has_work && is_over && !fleet.work.keeps {
        fleet.state = FleetState::Ending;
        fleet.why = None;
        return fleet.save(engine);
    }
    let waits = tasks.iter().any(|task| task.state == TaskState::Waiting);
    if !stops.is_asked()
        && let Err(refusal) = replace(engine, fleet, has_work && !waits, stops).await
    {
        why = Some(refusal);
    }
    let records = engine.store.list(false)?;
    let (now, members) = (engine.now(), fleet.members(&records));
    if members.values().all(super::Member::is_gone) && (now >= fleet.end || !may_replace(fleet)) {
        // Nothing is left that could go on with it.
        fleet.state = FleetState::Ending;
    }
    fleet.why = why.map(|why| why.message);
    fleet.save(engine)
}

fn may_replace(fleet: &Fleet) -> bool {
    fleet.replaces > 0 && fleet.failed < MOST_FAILED
}

/// Starts one server for a member that was lost, when the person allowed it. One at a time for each look,
/// because a provider that takes back many at once would take back the new ones too.
async fn replace(
    engine: &Engine,
    fleet: &mut Fleet,
    has_nothing_to_do: bool,
    stops: &Stops,
) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let asked = engine.store.ends_asked()?;
    let members = fleet.members(&records);
    // Lost is only what its provider says is gone, before its time, and what nobody asked for. A server that
    // does not answer is not lost.
    let lost = (1..=fleet.wanted).find_map(|number| match members.get(&number) {
        None => Some((number, 2)),
        Some(one) => {
            let is_early = one.server.gone_at.is_some_and(|gone| gone < fleet.end);
            let is_lost = one.is_gone() && is_early && !asked.contains(one.record.id.as_str());
            is_lost.then_some((number, one.attempt + 1))
        }
    });
    let Some((number, attempt)) = lost else {
        return Ok(());
    };
    if fleet.replaces == 0 || has_nothing_to_do {
        return Ok(());
    }
    if fleet.failed >= MOST_FAILED {
        return Err(cannot(format!(
            "{MOST_FAILED} starts in a row failed, so no lost server is replaced any more"
        )));
    }
    let replaced = fleet.replaced(&records);
    if replaced >= fleet.replaces {
        return Err(cannot(format!(
            "It has replaced {}, which is all it may",
            count(replaced as usize, "lost server")
        )));
    }
    let left = fleet.end.duration_since(engine.now());
    if left < SHORTEST {
        return Err(cannot(
            "A lost server is not replaced, because the fleet ends within the hour".to_owned(),
        ));
    }
    let shared = fleet.shared();
    // One that nobody can read may be the member that looks lost.
    all_read(&records, &shared.whose)?;
    let config = config_of(engine, fleet.file.as_ref(), fleet.folder.as_deref())?;
    let order = Order {
        provider: &fleet.provider,
        profile: &fleet.profile,
        config: &config,
        shared: Some(&shared),
        goes_on: &|| fleet.is_ending(engine).map(|is_ending| !is_ending),
    };
    steps::reached("fleet.replacing");
    let request = fleet.request(number, attempt, left, None);
    let started = many::start(engine, &order, &[request], stops).await?.pop();
    match started {
        Some(Ok(_)) => {
            fleet.failed = 0;
            Ok(())
        }
        Some(Err(why)) => {
            // Without room for it nothing was tried, and room may come back when another server ends.
            if !matches!(why.cause, Cause::CapReached | Cause::Stopped) {
                fleet.failed += 1;
            }
            Err(why)
        }
        None => Ok(()),
    }
}

fn cannot(what: String) -> Refusal {
    Refusal::new(Cause::Stopped, what, "Start another fleet for what is left")
}

impl Fleet {
    /// How many servers were started for a place that had one before.
    pub(crate) fn replaced(&self, records: &anyrig_store::Records) -> u32 {
        let all = self.servers(records);
        let later = all.iter().filter(|one| one.attempt > 1).count();
        u32::try_from(later).unwrap_or(u32::MAX)
    }
}
