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
    server: OnceLock<RecordId>,
    /// The one that was tried after the first, when the provider had started none of those.
    second: OnceLock<RecordId>,
}

impl Stop {
    /// Asks for it. False when it was asked for already.
    pub fn ask(&self) -> bool {
        self.asked.ask() == 1
    }

    /// The server that the start wrote down. Until then nothing can have started.
    pub fn server(&self) -> Option<&RecordId> {
        self.second.get().or(self.server.get())
    }

    pub(crate) fn is_asked(&self) -> bool {
        self.asked.times() > 0
    }

    pub(crate) fn is_for(&self, server: &RecordId) {
        if self.server.set(server.clone()).is_err() {
            let _ = self.second.set(server.clone());
        }
    }

    /// Done once it was asked for.
    pub(crate) async fn comes(&self) {
        self.asked.reaches(1).await;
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
