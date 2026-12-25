//! The end of a fleet: all members, each with its own proof, and each confirmed gone by its provider.

use anyrig_actions::{
    Engine,
    end::all,
    find::{self, Server},
};
use anyrig_base::steps;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::count,
};

use crate::{
    fleet::{
        Fleet, FleetState,
        store::{TaskState, put, tasks},
    },
    kept,
    many::all_read,
};

/// Writes down that the fleet ends. From here on nothing is replaced, also after a crash, and the next look
/// ends the members. A fleet that is gone already stays so.
pub fn ask_to_end(engine: &Engine, word: &str) -> Result<Fleet, Refusal> {
    let id = kept::find::<Fleet>(&engine.store, word)?.id;
    let now = engine.now();
    let fleet = engine.store.write(|change| {
        // Read inside the change: a look may be writing the fleet at this moment.
        let mut fleet: Fleet = kept::get_in(change, &id)?;
        if fleet.state != FleetState::Gone {
            fleet.state = FleetState::Ending;
            fleet.why = None;
            fleet.changed_at = now;
            kept::put(change, &fleet)?;
        }
        Ok(fleet)
    })?;
    steps::reached("fleet.ending");
    Ok(fleet)
}

/// Ends every member that is not gone, and closes the fleet once all are. One that cannot be ended keeps it open,
/// and so does one that may be a member and cannot be read, so that the next look tries again.
pub(super) async fn finish(engine: &Engine, fleet: &mut Fleet) -> Result<(), Refusal> {
    give_up(engine, fleet)?;
    let records = engine.store.list(false)?;
    let open: Vec<Server> = fleet
        .servers(&records)
        .iter()
        .filter(|one| !one.is_gone())
        .map(|one| find::one(engine, one.record.id.as_str()))
        .collect::<Result<_, _>>()?;
    let ends = all(engine, &open, &|_, _| {}).await;
    // A key that is left costs nothing, and the next start deletes it.
    let failed: Vec<_> = ends
        .into_iter()
        .filter_map(Result::err)
        .filter(|why| why.cause != Cause::KeyLeft)
        .collect();
    if let Some(first) = failed.first() {
        let why = format!(
            "{} may still cost money: {}",
            count(failed.len(), "server"),
            first.message
        );
        fleet.not_ended = Some(why);
        return fleet.save(engine);
    }
    if let Err(why) = all_read(&records, &fleet.shared().whose) {
        fleet.not_ended = Some(why.message);
        return fleet.save(engine);
    }
    fleet.not_ended = None;
    fleet.state = FleetState::Gone;
    fleet.save(engine)
}

/// What has not ended by now is never done: its server goes.
fn give_up(engine: &Engine, fleet: &Fleet) -> Result<(), Refusal> {
    let now = engine.now();
    let left: Vec<_> = tasks(&engine.store, &fleet.id)?
        .into_iter()
        .filter(|task| !task.state.is_over())
        .collect();
    if left.is_empty() {
        return Ok(());
    }
    engine.store.write(|change| {
        for mut task in left {
            task.state = TaskState::GivenUp;
            task.ended_at = Some(now);
            put(change, &fleet.id, &task)?;
        }
        Ok(())
    })
}
