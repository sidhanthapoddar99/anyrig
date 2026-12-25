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
    agreed::all_read,
    fleet::{
        Fleet, FleetState,
        pieces::{TaskState, put, tasks},
    },
    table,
};

/// Writes down that the fleet ends. From here on nothing is replaced, also after a crash, and the next look
/// ends the members. A fleet that is gone already stays so.
pub fn ask_to_end(engine: &Engine, word: &str) -> Result<Fleet, Refusal> {
    let id = table::find::<Fleet>(&engine.store, word)?.id;
    let now = engine.now();
    let fleet = engine.store.write(|change| {
        // Read inside the change: a look may be writing the fleet at this moment.
        let mut fleet: Fleet = table::get_in(change, &id)?;
        if fleet.state != FleetState::Gone {
            fleet.state = FleetState::Ending;
            fleet.why = None;
            fleet.changed_at = now;
            table::put(change, &fleet)?;
        }
        Ok(fleet)
    })?;
    steps::reached("fleet.ending");
    Ok(fleet)
}

/// Ends every member that is not gone, and closes the fleet once all are. One that cannot be ended keeps it open,
/// and so does one that may be a member and cannot be read, so that the next look tries again.
pub(super) async fn finish(engine: &Engine, fleet: &mut Fleet) -> Result<(), Refusal> {
    let records = engine.store.list(false)?;
    let open: Vec<Server> = fleet
        .servers(&records)
        .iter()
        .filter(|one| !one.is_gone())
        .map(|one| find::one(engine, one.record.id.as_str()))
        .collect::<Result<_, _>>()?;
    let (ends, _) = all(engine, &open, &|_, _| {}).await;
    // A key that is left costs nothing, and the next start deletes it.
    let failed: Vec<_> = ends
        .into_iter()
        .filter_map(Result::err)
        .filter(|why| why.cause != Cause::KeyLeft)
        .collect();
    let not_ended = failed.first().map(|first| {
        format!(
            "{} may still cost money: {}",
            count(failed.len(), "server"),
            first.message
        )
    });
    let not_read = || all_read(&records, &fleet.shared().whose).err();
    fleet.not_ended = not_ended.or_else(|| not_read().map(|why| why.message));
    if fleet.not_ended.is_none() {
        give_up(engine, fleet, true)?;
        fleet.state = FleetState::Gone;
    }
    fleet.save(engine)
}

/// Nobody begins what still waits, because the time of the fleet is over. With `all` what runs is given up too:
/// its server is gone.
pub(super) fn give_up(engine: &Engine, fleet: &Fleet, all: bool) -> Result<(), Refusal> {
    let now = engine.now();
    engine.store.write(|change| {
        for mut task in tasks(&engine.store, &fleet.id)? {
            let why = match task.state {
                TaskState::Waiting => "the fleet ended before it began",
                TaskState::Running if all => "the fleet ended while it ran",
                _ if all && !task.fetched => {
                    // Its result is known. What was only on the server is gone with it.
                    task.fetched = true;
                    let lacks = "what it left did not come here before the fleet ended";
                    task.why.get_or_insert_with(|| lacks.to_owned());
                    put(change, &fleet.id, &task)?;
                    continue;
                }
                _ => continue,
            };
            // What ran and was cut off may have done some of it. What waited did nothing.
            task.is_over(
                if task.state == TaskState::Running {
                    TaskState::Lost
                } else {
                    TaskState::GivenUp
                },
                Some(why.to_owned()),
                now,
            );
            task.fetched = true;
            put(change, &fleet.id, &task)?;
        }
        Ok(())
    })
}
