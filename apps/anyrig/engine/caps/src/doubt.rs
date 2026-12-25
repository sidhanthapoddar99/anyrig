//! What hides a cost, so that nobody can tell what is left of a cap.

use anyrig_store::Damaged;
use anyrig_types::{cause::Cause, id::RecordId, server::ServerState};
use jiff::Timestamp;

use crate::{Hidden, Money};

const UPDATE: &str = "Update anyrig, and it can be read again: anyrig update";

/// Something that hides a cost, so that nobody can tell what is left of a cap.
#[derive(Clone, Debug)]
pub struct Doubt {
    pub(crate) cause: Cause,
    pub(crate) why: String,
    pub(crate) fix: String,
}

impl Doubt {
    pub(crate) fn by_open(one: &Damaged) -> Self {
        let id = &one.id;
        Self {
            cause: Cause::RecordDamaged,
            why: format!("record {id} cannot be read, so its cost is not known"),
            fix: if one.is_newer {
                UPDATE.to_owned()
            } else if one.is_kept() {
                format!(
                    "Delete what it stands for: anyrig snapshot rm {id}, which takes any of these IDs"
                )
            } else {
                format!("End its server first: anyrig down {id}")
            },
        }
    }

    /// A damaged record may belong to any account, because a row whose body cannot be read proves nothing else
    /// about itself.
    pub(crate) fn by_hidden(one: &Hidden<'_>) -> Self {
        let id = one.id;
        Self {
            cause: Cause::RecordDamaged,
            why: format!("record {id} cannot be read, so its cost is not known"),
            fix: if one.is_newer {
                UPDATE.to_owned()
            } else {
                say_it(id)
            },
        }
    }

    /// It may belong to any account, because the one in its proof can have another name by now.
    pub(crate) fn by_proof(id: &RecordId) -> Self {
        Self {
            cause: Cause::RecordDamaged,
            why: format!(
                "anyrig started server {id} here, and the database knows nothing about it"
            ),
            fix: format!("End that server first: anyrig down {id}"),
        }
    }

    pub(crate) fn by_kept_proof(id: &RecordId) -> Self {
        Self {
            cause: Cause::RecordDamaged,
            why: format!(
                "anyrig made something with the ID {id} here that is kept at a provider, and the database knows \
                 nothing about it"
            ),
            fix: "See what it is, and how to delete it: anyrig status".to_owned(),
        }
    }

    /// Whether the money of this server hides a cost since `from`.
    pub(crate) fn by_server(one: &Money<'_>, from: Timestamp) -> Option<Self> {
        let (id, server) = (&one.record.id, one.server);
        let is_open = one.record.is_open();
        if is_open && one.still_reserved.is_none() {
            return Some(Self {
                cause: Cause::RecordDamaged,
                why: format!("the record of what is set aside for server {id} is missing"),
                fix: format!("End that server first: anyrig down {id}"),
            });
        }
        // All that is set aside for a start counts until its result is known, so nothing is missing then.
        let is_counted = is_open && server.state == ServerState::Wanted;
        let is_past = server.gone_at.is_some_and(|gone| gone < from);
        if one.counted.is_some() || is_counted || is_past {
            return None;
        }
        Some(if is_open {
            Self {
                cause: Cause::CannotTell,
                why: format!("nobody knows what server {id} has cost"),
                fix: format!("End that server first: anyrig down {id}"),
            }
        } else {
            Self {
                cause: Cause::RecordDamaged,
                why: format!("the record of what server {id} did cost is missing"),
                fix: say_it(id.as_str()),
            }
        })
    }
}

/// How the caps can be told again.
fn say_it(id: &str) -> String {
    format!(
        "Look in the provider's own bill what it did cost, and write that down: anyrig cost {id} <dollars>"
    )
}
