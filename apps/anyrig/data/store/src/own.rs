//! The way to the tables that belong to one crate each. The records stay with this crate: whoever changes a
//! table of its own together with a record does both in one change.

use anyrig_types::cause::Refusal;
use rusqlite::Connection;

use crate::{Change, Store, failed};

/// The refusal for a query of a crate's own that failed.
pub fn refused(what: &str, error: &rusqlite::Error) -> Refusal {
    failed(what, error)
}

impl Store {
    /// For reading the tables of one crate. Nothing is written over it, because only a [`Change`] is whole.
    pub const fn tables(&self) -> &Connection {
        &self.connection
    }
}

impl Change<'_> {
    /// The tables of one crate, inside this change.
    pub fn tables(&self) -> &Connection {
        &self.transaction
    }
}
