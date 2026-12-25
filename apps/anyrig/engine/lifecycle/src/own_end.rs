//! The server's own end, wherever it sits: at the provider, or in a timer or a program on the server.

use anyrig_provider_contract::OwnEnd;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use jiff::Timestamp;

use crate::Lifecycle;

/// The server of a record, and what it was made with.
#[derive(Clone, Copy)]
pub(crate) struct Made<'a> {
    pub(crate) id: &'a RecordId,
    pub(crate) provider_id: &'a str,
    pub(crate) parts: &'a [String],
}

impl Lifecycle<'_> {
    /// When the server ends by itself, read back from where that end sits. `None` when nothing ends it.
    pub(crate) async fn own_end(&self, made: Made<'_>) -> Result<Option<Timestamp>, Refusal> {
        match self.provider.abilities().own_end {
            OwnEnd::Never => Ok(None),
            OwnEnd::ByCallFromInside if self.is_linked() => {
                self.end_over_link(made).await.map(Some)
            }
            // Nothing sets that timer over ssh yet, so no such server is ever taken as proved.
            OwnEnd::ByCallFromInside => {
                Err(self.provider.cannot("end a server from inside").into())
            }
            OwnEnd::ByProvider => Ok(self.provider.prove_end(made.provider_id).await?),
            OwnEnd::ByTimerInside => {
                self.ends_when_off(made).await?;
                self.access(made.id).own_end(self.clock).await.map(Some)
            }
        }
    }

    /// The same for a server whose end may just have been moved halfway.
    pub(crate) async fn settled_end(&self, made: Made<'_>) -> Result<Option<Timestamp>, Refusal> {
        if self.provider.abilities().own_end != OwnEnd::ByTimerInside {
            return self.own_end(made).await;
        }
        self.ends_when_off(made).await?;
        let access = self.access(made.id);
        access.settle_own_end(self.clock).await.map(Some)
    }

    /// Gives the server a later end. Whether it was moved is for the two above to say.
    pub(crate) async fn move_end(&self, made: Made<'_>, end: Timestamp) -> Result<(), Refusal> {
        match self.provider.abilities().own_end {
            OwnEnd::ByTimerInside => self.access(made.id).move_own_end(end).await,
            OwnEnd::ByCallFromInside if self.is_linked() => {
                self.way_to(made).await?.move_own_end(end).await
            }
            _ => Ok(self.provider.move_end(made.provider_id, end).await?),
        }
    }

    /// A timer that turns the server off is an end only where the provider then ends it too, disk included.
    async fn ends_when_off(&self, made: Made<'_>) -> Result<(), Refusal> {
        if self
            .provider
            .ends_when_off(made.provider_id, made.parts)
            .await?
        {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::EndNotProved,
            format!(
                "{} does not show that server {} is gone with its disk once it turns itself off",
                self.provider.name(),
                made.provider_id
            ),
            "Try again. If it stays, report it",
        ))
    }
}
