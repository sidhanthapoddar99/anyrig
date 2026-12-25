//! The numbers of a model over time: one row a minute.

use anyrig_actions::Engine;
use anyrig_store::refused;
use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::{SignedDuration, Timestamp};
use rusqlite::params;

use crate::model::{SampleView, metrics::Numbers};

const MINUTE: i64 = 60_000;

/// Writes the numbers of this minute, unless they are there already.
pub(super) fn sample(engine: &Engine, model: &RecordId, numbers: &Numbers) -> Result<(), Refusal> {
    if *numbers == Numbers::default() {
        return Ok(());
    }
    let minute = engine.now().as_millisecond().div_euclid(MINUTE) * MINUTE;
    engine.store.write(|change| {
        let row = params![
            model.as_str(),
            minute,
            numbers.running,
            numbers.waiting,
            numbers.cache,
            numbers.prompt_tokens,
            numbers.generation_tokens
        ];
        change
            .tables()
            .execute(
                "INSERT INTO model_samples
                     (model, at, running, waiting, cache, prompt_tokens, generation_tokens)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT (model, at) DO NOTHING",
                row,
            )
            .map_err(|e| refused("could not keep the numbers of a model", &e))?;
        Ok(())
    })
}

/// The rows of the last while, oldest first.
pub(super) fn samples(
    engine: &Engine,
    model: &RecordId,
    last: SignedDuration,
) -> Result<Vec<SampleView>, Refusal> {
    let from = engine.now().checked_sub(last).unwrap_or(Timestamp::MIN);
    let read = || -> rusqlite::Result<Vec<SampleView>> {
        let mut query = engine.store.tables().prepare(
            "SELECT at, running, waiting, cache, prompt_tokens, generation_tokens FROM model_samples
             WHERE model = ?1 AND at >= ?2 ORDER BY at",
        )?;
        let rows = query.query_map(params![model.as_str(), from.as_millisecond()], |row| {
            Ok(SampleView {
                at: Timestamp::from_millisecond(row.get(0)?).unwrap_or(Timestamp::UNIX_EPOCH),
                running: row.get(1)?,
                waiting: row.get(2)?,
                cache: row.get(3)?,
                prompt_tokens: row.get(4)?,
                generation_tokens: row.get(5)?,
            })
        })?;
        rows.collect()
    };
    read().map_err(|e| refused("could not be read", &e))
}
