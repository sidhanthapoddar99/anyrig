//! Ending a command that was left running on a server, by the ID of its run.

use anyrig_access::{Remains, StopRun, leave_run};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, Record},
};

use crate::{Engine, find};

/// One run and the server that it is on.
#[derive(Clone, Debug)]
pub struct Stopping {
    pub run: Record,
    pub server: Record,
}

/// The open run with this ID.
pub fn one(engine: &Engine, id: &RecordId) -> Result<Stopping, Refusal> {
    let none = |what: String| {
        Refusal::new(
            Cause::NotFound,
            what,
            "See what runs: anyrig ps, and what ran: anyrig history",
        )
    };
    let Some(Row::Sound(run)) = engine.store.get(id)? else {
        return Err(none(format!("There is no run {id}")));
    };
    let Body::Run(its) = &run.body else {
        return Err(none(format!("Record {id} is no run")));
    };
    if its.ended_at.is_some() {
        return Err(none(format!("Run {id} has ended already")));
    }
    let server = its.server.clone();
    match engine.store.get(&server)? {
        Some(Row::Sound(server)) => Ok(Stopping {
            run: *run,
            server: *server,
        }),
        _ => Err(Refusal::new(
            Cause::RecordDamaged,
            format!("The record of server {server}, where run {id} is, cannot be read"),
            "Look at the server yourself",
        )),
    }
}

/// Every open run of this computer on one server.
pub fn all_on(engine: &Engine, word: &str) -> Result<Vec<Stopping>, Refusal> {
    let server = find::to_work_on(engine, word)?.on_record(engine)?;
    let runs = engine.host(&server).open_runs()?;
    let with = |run| Stopping {
        run,
        server: server.clone(),
    };
    Ok(runs.into_iter().map(with).collect())
}

/// Closes the record of a run that nobody follows any more, and ends nothing. It is for a person who looked at the
/// server, because some servers can never say whether something of a run is left.
pub fn close(engine: &Engine, id: &RecordId) -> Result<Record, Refusal> {
    leave_run(&engine.home, &engine.store, &engine.node, id, engine.now())
}

/// Ends it with everything that it started, and says what is left. A process is never ended by its number alone.
pub async fn stop(engine: &Engine, stopping: &Stopping) -> Result<StopRun, Refusal> {
    let host = engine.host(&stopping.server);
    let stopped = host.stop_run(&stopping.run.id).await?;
    let id = &stopping.run.id;
    match &stopped.remains {
        Remains::Nothing | Remains::Restarted => Ok(stopped),
        Remains::These(left) => Err(Refusal::new(
            Cause::CannotTell,
            format!("Not all of run {id} could be ended. These processes are left: {left}"),
            format!(
                "Look at them: anyrig exec {} -- ps -fp {}",
                stopping.server.id,
                left.replace(' ', ",")
            ),
        )),
        Remains::NotKnown(why) => Err(Refusal::new(
            Cause::CannotTell,
            format!("Nobody can tell whether something of run {id} is left: {why}"),
            format!(
                "Look at it: anyrig exec {} -- ps -ef. When nothing of it is there, close it: anyrig stop {id} \
                 --close",
                stopping.server.id
            ),
        )),
    }
}
