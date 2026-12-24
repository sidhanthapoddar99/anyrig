//! The terminal UI.

mod app;
mod events;
mod fmt;
mod pages;
mod shell;
mod terminal;
mod text;
mod theme;
mod widgets;

use std::sync::Arc;

use anyrig_inventory::Inventory;
use anyrig_types::cause::{Cause, Refusal};

/// Opens it on the page at this address, such as `servers/past`, and comes back when the person leaves.
pub fn run(inventory: Inventory, page: &str) -> Result<(), Refusal> {
    let place = events::place(page).ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            format!("There is no page called {page}"),
            "Leave it out, or use one such as servers, spending or settings",
        )
    })?;
    events::run(Arc::new(inventory), place)
}

#[cfg(test)]
mod testing;
