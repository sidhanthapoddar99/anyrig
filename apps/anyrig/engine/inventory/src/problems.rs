//! What needs a person.

use anyrig_store::Records;
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::{LATE, ServerState},
};
use jiff::Timestamp;

use crate::view::Problem;

impl From<Refusal> for Problem {
    fn from(refusal: Refusal) -> Self {
        Self {
            refusal,
            server: None,
        }
    }
}

pub(crate) fn damaged(records: &Records) -> impl Iterator<Item = Problem> {
    records.damaged.iter().filter(|one| one.open).map(|one| {
        Refusal::new(
            Cause::RecordDamaged,
            format!("Record {} cannot be read: {}", one.id, one.why),
            "Look for its server in the provider's own console, and end it there",
        )
        .into()
    })
}

/// A server that may bill and that nothing ends any more. A step that began a moment ago is no problem,
/// because anyrig may still be at work on it.
pub(crate) fn stuck(record: &Record, now: Timestamp) -> Option<Problem> {
    let server = record.server()?;
    let name = &record.name;
    let waited = now.duration_since(record.changed_at) > LATE;
    let message = match server.state {
        ServerState::Proved if now.duration_since(server.reserved_end) > LATE => {
            format!(
                "{name} is past its end, and anyrig cannot confirm that it has stopped. It may still cost \
                 money"
            )
        }
        ServerState::Wanted if waited => {
            format!("anyrig does not know whether {name} was started. It may run and cost money")
        }
        ServerState::Pending if waited => {
            format!("{name} has not proved that it ends by itself. It may go on costing money")
        }
        ServerState::Ending if waited => {
            format!("anyrig cannot confirm that {name} has stopped. It may still cost money")
        }
        _ => return None,
    };
    // Before the provider has answered, the name it was asked for is all there is to look for.
    let there = server
        .provider_id
        .clone()
        .unwrap_or_else(|| format!("anyrig-{}", record.id));
    Some(Problem {
        refusal: Refusal::new(
            Cause::CannotTell,
            message,
            format!("Look for {there} in the provider's own console, and end it there"),
        ),
        server: Some(record.id.clone()),
    })
}
