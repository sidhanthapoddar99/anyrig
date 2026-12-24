//! The terminal UI.

use anyrig_inventory::Inventory;
use anyrig_types::cause::{Cause, Refusal};

/// Opens it on the page at this address, such as `servers/past`, and comes back when the person leaves.
pub fn run(_inventory: Inventory, page: &str) -> Result<(), Refusal> {
    if anyrig_pages::find(page).is_none() {
        return Err(Refusal::new(
            Cause::Usage,
            format!("There is no page called {page}"),
            "Leave it out, or use one such as servers, spending or settings",
        ));
    }
    Err(Refusal::new(
        Cause::Unsupported,
        "The terminal UI is not built yet",
        "Use anyrig serve",
    ))
}
