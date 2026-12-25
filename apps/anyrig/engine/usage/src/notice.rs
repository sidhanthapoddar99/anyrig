//! Tells a person of a server that does nothing.

use anyrig_config::IDLE_OK;
use anyrig_inventory::{
    Seen,
    view::{Notice, ServerView},
};
use anyrig_types::{
    cause::Refusal,
    server::ServerState,
    words::{clean, span},
};

use crate::{
    idle::Use,
    of_servers::{Reading, Subject, Watching},
};

/// One notice for each rented server that is idle now. One of the person's own costs nobody anything by that. Its
/// ID stays the same for as long as that goes on, so that nobody is told twice.
///
/// Nothing that goes wrong here is told, because the answer that it stands in is about servers that cost money,
/// and `anyrig usage` says what is wrong.
pub fn notices(seen: &Seen<'_>) -> Result<Vec<Notice>, Refusal> {
    Ok(all(seen).unwrap_or_default())
}

fn all(seen: &Seen<'_>) -> Result<Vec<Notice>, Refusal> {
    let snapshot = seen.snapshot;
    let is_meant = |server: &&ServerView| {
        let is_quiet = server
            .labels
            .get(IDLE_OK.0)
            .is_some_and(|its| its == IDLE_OK.1);
        server.open && server.state == ServerState::Proved && !is_quiet
    };
    let servers = snapshot.servers.iter().filter(is_meant);
    let watching = Watching::of(snapshot);
    let mut notices = Vec::new();
    for server in servers {
        let of = Subject::rented(server);
        let reading = Reading {
            home: seen.home,
            store: seen.store,
            snapshot,
            watching,
            of: &of,
        };
        let (_, its) = reading.stands()?;
        let Use::Idle { since } = its else {
            continue;
        };
        notices.push(Notice {
            id: format!("idle-{}-{}", server.id, since.as_second()),
            message: format!(
                "{} has been idle for {} and costs {}",
                clean(&server.name),
                span(snapshot.read_at.duration_since(since)),
                server.price
            ),
            fix: format!("End it: {}", of.end()),
            account: server.account.clone(),
            server: Some(server.id.clone()),
            page: None,
            since: Some(since),
        });
    }
    Ok(notices)
}
