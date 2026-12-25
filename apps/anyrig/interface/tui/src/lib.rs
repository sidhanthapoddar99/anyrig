//! The terminal UI.

mod app;
mod events;
mod pages;
mod shell;
mod terminal;
mod text;
mod theme;
mod widgets;

use std::sync::{Arc, mpsc::Receiver};

use anyrig_actions::jobs::{Jobs, fresh_key};
use anyrig_inventory::Inventory;
use anyrig_jobs::Ways;
use anyrig_types::cause::{Cause, Refusal};

use events::source::Own;

/// Opens it on the page at this address, such as `servers/past`, and comes back when the person leaves.
///
/// `ways` opens the background jobs of the same home. What the person starts here goes into `jobs`, and `changed` hears of every change of it. Work can still go
/// on when this comes back, so the caller has to wait for it.
pub fn run(
    inventory: Inventory,
    jobs: Jobs,
    ways: Ways,
    changed: Receiver<()>,
    page: &str,
) -> Result<(), Refusal> {
    let place = events::place(page).ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            format!("There is no page called {page}"),
            "Leave it out, or use one such as servers, spending or settings",
        )
    })?;
    let own = Own {
        inventory,
        jobs,
        ways,
    };
    events::run(Arc::new(own), changed, fresh_key()?, place)
}

#[cfg(test)]
mod testing;
