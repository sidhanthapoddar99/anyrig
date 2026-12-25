//! What needs a person.

use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
    server::{LATE, Server, ServerState},
    words::span,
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

/// A server that may bill and that nothing ends any more. A step that began a moment ago is no problem,
/// because anyrig may still be at work on it.
pub(crate) fn stuck(record: &Record, now: Timestamp) -> Option<Problem> {
    let server = record.server()?;
    let name = &record.name;
    let waited = record.is_late(now);
    let end = server.proved_end.unwrap_or(server.reserved_end);
    let message = match server.state {
        ServerState::Proved if now.duration_since(end) > LATE => {
            format!(
                "{name} should have ended {} ago, and anyrig cannot confirm that it has stopped. It may still \
                 cost money",
                span(now.duration_since(end))
            )
        }
        ServerState::Proved if server.not_running_since.is_some() => {
            return Some(not_running(record, server));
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
            format!(
                "End it: anyrig down {}. If that fails, look for {there} in the provider's own console",
                record.id
            ),
        ),
        server: Some(record.id.clone()),
    })
}

/// A server that has stopped before its end is no danger to the money that was set aside, so the person decides:
/// what lies on it goes with its end.
fn not_running(record: &Record, server: &Server) -> Problem {
    let there = server.provider_id.as_deref().unwrap_or_default();
    Problem {
        refusal: Refusal::new(
            Cause::EndNotProved,
            format!(
                "{} does not run any more, says its provider. So it cannot end itself, and its disk may still cost \
                 money. anyrig ends it with every file on it once its end has passed",
                record.name
            ),
            format!(
                "End it now, with every file on it: anyrig down {}. To save the files first, start {there} again \
                 in the provider's own console",
                record.id
            ),
        ),
        server: Some(record.id.clone()),
    }
}
