//! Stopping a start on request, such as Ctrl+C.
//!
//! A start is never cut off where it stands, because the provider may just be making the server and nobody
//! would know its ID. It looks between its steps whether it was told to stop, and then ends what it started.

use std::sync::OnceLock;

use anyrig_base::stop::Asked;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

/// Tells a start to stop, from any thread and at any moment.
#[derive(Debug, Default)]
pub struct Stop {
    asked: Asked,
    servers: OnceLock<Vec<RecordId>>,
    /// Those that were tried after the first, when the provider had started none of them.
    second: OnceLock<Vec<RecordId>>,
}

impl Stop {
    /// Asks for it. False when it was asked for already.
    pub fn ask(&self) -> bool {
        self.asked.ask() == 1
    }

    /// The servers that the start wrote down last, at one moment. Until then nothing can have started.
    pub fn servers(&self) -> &[RecordId] {
        let last = self.second.get().or(self.servers.get());
        last.map_or(&[], Vec::as_slice)
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.asked.times() > 0
    }

    pub(crate) fn is_for(&self, servers: Vec<RecordId>) {
        if let Err(servers) = self.servers.set(servers) {
            let _ = self.second.set(servers);
        }
    }

    /// Done once it was asked for.
    pub(crate) async fn comes(&self) {
        self.asked.reaches(1).await;
    }
}

/// Tells one start of a group to stop: because somebody asked for it, or because the group has failed.
pub(crate) struct Halt<'s> {
    stop: &'s Stop,
    group: Asked,
}

impl<'s> Halt<'s> {
    pub(crate) fn by(stop: &'s Stop) -> Self {
        Self {
            stop,
            group: Asked::default(),
        }
    }

    /// The group has failed, so none of its servers is worth its money.
    pub(crate) fn ask(&self) {
        self.group.ask();
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.stop.is_asked() || self.group.times() > 0
    }

    /// Done once it was asked for.
    pub(crate) async fn comes(&self) {
        tokio::select! {
            () = self.stop.comes() => {}
            () = self.group.reaches(1) => {}
        }
    }
}

/// The refusal for a start that stopped before it asked the provider for anything.
pub(crate) fn nothing_started() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was told to stop, and nothing was started",
        "Ask again when you need the server",
    )
}
