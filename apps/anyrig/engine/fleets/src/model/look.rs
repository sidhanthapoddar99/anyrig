//! One look at a model: its program is watched, or it ends.

use anyrig_actions::Engine;
use anyrig_base::{files, lock::Lock, steps};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

use crate::{
    kept,
    many::{all_read, end_one},
    model::{Doors, Model, ModelState, key, server, watch},
    unit,
};

/// How much of what its program printed is kept here.
const OUTPUT: u32 = 256 * 1024;

/// Does what is next for this model. Nothing when another program is at work on it.
pub async fn look(
    engine: &Engine,
    id: &RecordId,
    doors: &mut Doors,
) -> Result<Option<Model>, Refusal> {
    let Some(_lock) = Lock::try_take(&engine.home.lock(id.as_str()))? else {
        return Ok(None);
    };
    let mut model: Model = kept::get(&engine.store, id)?;
    match model.state {
        // The lock is free, so whoever started it is gone, and with it the secrets that its program needs.
        ModelState::Starting => {
            let why = "The program that started it stopped halfway, so it is ended".to_owned();
            model.ends_because(engine, why)?;
        }
        ModelState::Loading | ModelState::Answering | ModelState::Silent => {
            watch::look(engine, &mut model, doors).await?;
        }
        ModelState::Ending | ModelState::Gone => {}
    }
    if model.state == ModelState::Ending {
        doors.close(id).await;
        finish(engine, &mut model).await?;
    }
    if model.state == ModelState::Gone {
        doors.close(id).await;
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
            keep_output(engine, model, &record).await;
            if model.on.is_some() {
                stop(engine, model, &record).await
            } else {
                end_one(engine, &record).await
            }
        }
        Err(why) => Err(why),
    };
    // A key of ssh that is left costs nothing, and the next start deletes it.
    if let Err(why) = ended
        && why.cause != Cause::KeyLeft
    {
        // Beside the reason of the end, which stays however often the end is tried.
        model.not_ended = Some(why.message);
        return model.save(engine);
    }
    key::forget(engine, model)?;
    model.not_ended = None;
    model.state = ModelState::Gone;
    model.save(engine)?;
    steps::reached("model.gone");
    Ok(())
}

/// Stops the program and its container, and leaves the server.
async fn stop(engine: &Engine, model: &Model, record: &Record) -> Result<(), Refusal> {
    let Some(id) = &model.unit else {
        return Ok(());
    };
    let host = engine.host(record);
    unit::stop(&host, id).await?;
    if let Some(docker) = model.docker {
        server::remove(&host, &Model::container(id), docker).await?;
    }
    // The secrets were only there for this program.
    unit::forget(&host, id).await?;
    match model.first_unit.as_ref().filter(|first| *first != id) {
        Some(first) => unit::forget(&host, first).await,
        None => Ok(()),
    }
}

/// Brings the last part of what its program printed here. Without an answer nothing is kept, and the end goes on,
/// because a server that costs money is never kept for its output.
pub(super) async fn keep_output(engine: &Engine, model: &Model, record: &Record) {
    let Some(id) = &model.unit else {
        return;
    };
    let host = engine.host(record);
    let Ok(text) = unit::said(&host, id, 1, OUTPUT, &model.secrets).await else {
        return;
    };
    if text.is_empty() {
        return;
    }
    if let Ok(folder) = key::folder(engine, model) {
        let _ = files::write_private(&folder.join("output"), text.as_bytes());
    }
}
