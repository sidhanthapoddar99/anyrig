//! The key that anyrig makes for a model.
//!
//! It keeps other programs of this computer from the model. The real lock is that nobody else reaches its port.
//! It lies in one file that only this user can read, and in no record, no log and no answer.

use std::path::PathBuf;

use anyrig_actions::Engine;
use anyrig_base::{files, random};
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    model::{Model, ModelState},
    table,
};

/// Where vLLM reads its key. On a command line everybody on the server could read it.
pub(super) const VARIABLE: &str = "VLLM_API_KEY";

pub(super) fn path(engine: &Engine, model: &Model) -> PathBuf {
    engine.home.model(&model.id).join("key")
}

/// Makes the key and keeps it here.
pub(super) fn make(engine: &Engine, model: &Model) -> Result<String, Refusal> {
    let bytes: [u8; 32] = random::bytes()?;
    let key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = path(engine, model);
    folder(engine, model)?;
    files::write_private(&path, key.as_bytes())?;
    Ok(key)
}

/// The model's folder in this home, made when it is missing.
pub(super) fn folder(engine: &Engine, model: &Model) -> Result<PathBuf, Refusal> {
    let folder = engine.home.model(&model.id);
    folder.parent().map_or(Ok(()), files::private_folder)?;
    files::private_folder(&folder)?;
    Ok(folder)
}

/// The key goes when the model does.
pub(super) fn forget(engine: &Engine, model: &Model) -> Result<(), Refusal> {
    let path = path(engine, model);
    if path.exists() {
        files::remove(&path)
    } else {
        Ok(())
    }
}

/// The key itself, for the one command that asks for exactly that.
pub fn the_key(engine: &Engine, word: &str) -> Result<String, Refusal> {
    let model: Model = table::find(&engine.store, word)?;
    let none = |what: String| Refusal::new(Cause::NotFound, what, "See it: anyrig models show");
    if !model.has_key {
        return Err(none(format!("anyrig made no key for {}", model.name)));
    }
    if model.state == ModelState::Gone {
        return Err(none(format!("{} is gone, and its key with it", model.name)));
    }
    let bytes = files::read_private(&path(engine, &model))?;
    let key = bytes.and_then(|bytes| String::from_utf8(bytes).ok());
    key.ok_or_else(|| none(format!("The key of {} is not on this computer", model.name)))
}
