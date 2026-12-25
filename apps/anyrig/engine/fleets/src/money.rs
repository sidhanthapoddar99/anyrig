//! What the servers of a fleet, a pool or a model cost. The caps add it up, and this only asks them.

use anyrig_actions::Engine;
use anyrig_caps::{Book, Sum};
use anyrig_store::Shared;
use anyrig_types::cause::Refusal;

/// What the servers under this limit did cost, and what is set aside for them.
pub(crate) fn sum(engine: &Engine, shared: &Shared) -> Result<Sum, Refusal> {
    let mut lost = engine.home.proofs()?;
    let records = engine.store.list(false)?;
    lost.retain(|id| !records.know(id));
    let book = Book::open(&records, &lost, &engine.config, engine.now(), engine.zone())?;
    book.sum_of(shared)
}
