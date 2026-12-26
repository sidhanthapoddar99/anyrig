//! One look at a model: its program is watched, or it ends.

use std::time::Duration;

use anyrig_actions::Engine;
use anyrig_base::{lock::Lock, steps, stop::Asked};
use anyrig_jobs::{Jobs, Tending};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use tokio::time::timeout;

use crate::{
    agreed::{all_read, end_one},
    model::{Door, Model, ModelState, key, watch},
    table,
};

/// How long an end waits for the program to stop and for its last output. A server that costs money is never kept
/// longer for that.
const LAST_WORDS: Duration = Duration::from_secs(20);

/// Does what is next for this model. Nothing when another program is at work on it. `door` is the way to it that this
/// program holds between two looks.
pub async fn look(
    engine: &Engine,
    id: &RecordId,
    asked: &Asked,
    door: &mut Door,
) -> Result<Option<Model>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    let mut model: Model = table::get(&engine.store, id)?;
    match model.state {
        // The lock is free, so whoever started it is gone, and with it the secrets that its program needs.
        ModelState::Starting => {
            let why = "The program that started it stopped halfway, so it is ended".to_owned();
            model.ends_because(engine, why)?;
        }
        ModelState::Loading | ModelState::Answering | ModelState::Silent => {
            watch::look(engine, &mut model, door, asked).await?;
        }
        ModelState::Ending | ModelState::Gone => {}
    }
    if model.state == ModelState::Ending {
        *door = Door::default();
        finish(engine, &mut model).await?;
    }
    Ok(Some(model))
}

/// The server of this model, open or past. Nothing when none was ever asked for.
pub(super) fn server_of(engine: &Engine, model: &Model) -> Result<Option<Record>, Refusal> {
    let records = engine.store.list(false)?;
    let key = model.server_key();
    let is_it = |record: &&Record| match &model.on {
        Some(on) => record.id == *on,
        None => {
            let its = record.server().and_then(|server| server.request.as_ref());
            its.is_some_and(|its| its.key == key)
        }
    };
    if let Some(found) = records.sound.iter().find(is_it) {
        return Ok(Some(found.clone()));
    }
    all_read(&records, &format!("model {}", model.name)).map(|()| None)
}

/// Ends the server of the model, or only the model on a server that somebody named for it. One that cannot be
/// ended stays open here, so that the next look tries again.
pub(super) async fn finish(engine: &Engine, model: &mut Model) -> Result<(), Refusal> {
    let ended = match server_of(engine, model) {
        Ok(None) => Ok(()),
        Ok(Some(record)) if !record.is_open() => Ok(()),
        Ok(Some(record)) => {
            let stopped = timeout(LAST_WORDS, stop(engine, model)).await;
            if model.on.is_some() {
                let late = |_| Err(is_late(&record));
                match stopped.unwrap_or_else(late) {
                    Ok(()) => {
                        let host = engine.host(&record);
                        host.forget_model(&model.id, model.docker).await
                    }
                    Err(why) => Err(why),
                }
            } else {
                end_one(engine, &record).await
            }
        }
        Err(why) => Err(why),
    };
    if let Err(why) = ended {
        // Beside the reason of the end, which stays however often the end is tried.
        model.not_ended = Some(why.message);
        return model.save(engine);
    }
    key::forget(engine, model)?;
    model.not_ended = None;
    model.state = ModelState::Gone;
    // Nothing starts it again.
    model.runs = model.runs.hidden();
    model.save(engine)?;
    steps::reached("model.gone");
    // Its server is gone, so its job is over too, and this look writes that down.
    if let Some(job) = &model.job {
        let _ = Jobs::of(engine)
            .tend(job, Tending::default(), &Asked::default())
            .await;
    }
    Ok(())
}

/// Stops the program, and brings the rest of its output here.
async fn stop(engine: &Engine, model: &Model) -> Result<(), Refusal> {
    let Some(job) = &model.job else {
        return Ok(());
    };
    match Jobs::of(engine).stop(job, &Asked::default()).await {
        // It never began.
        Err(why) if why.cause == Cause::NotFound => Ok(()),
        stopped => stopped.map(drop),
    }
}

fn is_late(record: &Record) -> Refusal {
    let id = &record.id;
    Refusal::new(
        Cause::CannotTell,
        format!("Server {id} did not say in time that the model has stopped"),
        format!("It is tried again. To be sure, end the server: anyrig down {id}"),
    )
}
