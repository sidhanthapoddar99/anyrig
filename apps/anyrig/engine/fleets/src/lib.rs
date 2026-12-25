//! Many servers as one, servers kept ready, and a model kept served.
//!
//! Three things here may start a server while nobody looks. So each of them begins with one yes of a person to a
//! frame: the kind of server, the logins that pay, the highest price of one, how many, the dollars in total, and an
//! end. It stands in its own record, and without such a record nothing here starts anything.
//!
//! These rules hold everywhere here:
//! - Every start goes through [`agreed`], which is the choice and the start that a person's own request takes. Each
//!   member, each waiting server and each model's server is an ordinary one, with its own proof and its own proved
//!   end. It ends by itself also when nothing of this runs.
//! - Which servers belong to a fleet, a pool or a model is read from the servers' own records: each one carries
//!   the request key that it was started with. So no crash leaves one that its fleet does not know.
//! - The limit is asked in the same change of the database that sets the money aside, beside every cap.
//! - What a provider does not say is no reason to start or to end anything. A silent provider has lost nothing.
//! - Work on a server is a job of `engine/jobs`, so it begins once, its output comes here, and how it ended is known
//!   or named as lost.

pub mod fleet;
pub mod keeper;
pub mod model;
pub mod pool;

mod agreed;
mod table;

pub use agreed::{Agreed, Looked};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

/// Refuses what was typed on a screen unless it is the whole name or the ID of what ends.
pub fn is_meant(name: &str, id: Option<&RecordId>, typed: &str) -> Result<(), Refusal> {
    let typed = typed.trim();
    if !typed.is_empty() && (typed == name.trim() || id.is_some_and(|id| id.as_str() == typed)) {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::Usage,
        format!("“{typed}” is not what ends this, so nothing was ended"),
        format!("Type its whole name: {name}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_name_ends_nothing() {
        let id = RecordId::from_parts(1, [1; 10]);
        for typed in ["", " ", "ben", "Bench", "bench-1"] {
            assert!(is_meant("bench", Some(&id), typed).is_err(), "{typed}");
        }
        assert!(is_meant("bench", Some(&id), " bench ").is_ok());
        assert!(is_meant("bench", Some(&id), id.as_str()).is_ok());
    }
}
