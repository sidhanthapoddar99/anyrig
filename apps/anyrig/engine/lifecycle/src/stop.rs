//! Stopping a start on request, such as Ctrl+C.
//!
//! A start is never cut off where it stands, because the provider may just be making the server and nobody
//! would know its ID. It looks between its steps whether it was told to stop, and then ends what it started.

use std::sync::OnceLock;

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use tokio::sync::watch;

/// Tells a start to stop, from any thread and at any moment.
#[derive(Debug, Default)]
pub struct Stop {
    asked: watch::Sender<bool>,
    server: OnceLock<RecordId>,
}

impl Stop {
    /// Asks for it. False when it was asked for already.
    pub fn ask(&self) -> bool {
        !self.asked.send_replace(true)
    }

    /// The server that the start wrote down. Until then nothing can have started.
    pub fn server(&self) -> Option<&RecordId> {
        self.server.get()
    }

    pub(crate) fn is_asked(&self) -> bool {
        *self.asked.borrow()
    }

    pub(crate) fn is_for(&self, server: &RecordId) {
        let _ = self.server.set(server.clone());
    }

    /// Done once it was asked for.
    pub(crate) async fn comes(&self) {
        // The sender lives in `self`, so waiting never fails.
        let _ = self.asked.subscribe().wait_for(|asked| *asked).await;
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
