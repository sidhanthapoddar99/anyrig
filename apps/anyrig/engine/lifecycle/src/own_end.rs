//! The server's own end, wherever it sits: at the provider, or in a timer or a program on the server.

use anyrig_access::Access;
use anyrig_provider_contract::{Boot, Keys, OwnEnd};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};
use jiff::Timestamp;

use crate::Lifecycle;

/// The server of a record, and what it was made with.
#[derive(Clone, Copy)]
pub(crate) struct Made<'a> {
    pub(crate) id: &'a RecordId,
    pub(crate) provider_id: &'a str,
    pub(crate) parts: &'a [String],
    /// What was agreed to for an hour.
    pub(crate) price: Usd,
}

impl Lifecycle<'_> {
    /// When the server ends by itself, read back from where that end sits. `None` when nothing ends it.
    pub(crate) async fn own_end(&self, made: Made<'_>) -> Result<Option<Timestamp>, Refusal> {
        match self.provider.abilities().own_end {
            OwnEnd::Never => Ok(None),
            OwnEnd::ByCallFromInside if self.is_linked() => {
                self.ends_from_inside(made).await?;
                let way = self.way_to(made).await?;
                way.own_end(self.clock).await.map(Some)
            }
            OwnEnd::ByCallFromInside => {
                self.ends_from_inside(made).await?;
                let end = self.access_now(made).await.called_end(self.clock).await?;
                // A server that is only stopped before then never makes that call.
                self.lasts_until(made, end).await?;
                Ok(Some(end))
            }
            OwnEnd::ByProvider => Ok(self.provider.prove_end(made.provider_id).await?),
            OwnEnd::ByTimerInside => {
                self.ends_when_off(made).await?;
                let access = self.access_now(made).await;
                access.own_end(self.clock).await.map(Some)
            }
        }
    }

    /// The same for a server whose end may just have been moved halfway.
    pub(crate) async fn settled_end(&self, made: Made<'_>) -> Result<Option<Timestamp>, Refusal> {
        if self.provider.abilities().own_end != OwnEnd::ByTimerInside {
            return self.own_end(made).await;
        }
        self.ends_when_off(made).await?;
        let access = self.access_now(made).await;
        access.settle_own_end(self.clock).await.map(Some)
    }

    /// Gives the server a later end, which has to be one that it lasts until. Whether it was moved is for the two
    /// above to say.
    pub(crate) async fn move_end(&self, made: Made<'_>, end: Timestamp) -> Result<(), Refusal> {
        self.provider.note_end(made.provider_id, end).await?;
        match self.provider.abilities().own_end {
            OwnEnd::ByTimerInside => self.access_now(made).await.move_own_end(end).await,
            OwnEnd::ByCallFromInside if self.is_linked() => {
                self.way_to(made).await?.move_own_end(end).await
            }
            OwnEnd::ByCallFromInside => self.access_now(made).await.move_called_end(end).await,
            _ => Ok(self.provider.move_end(made.provider_id, end).await?),
        }
    }

    /// Refuses an end that the server does not live to see, and a price that nobody agreed to.
    pub(crate) async fn lasts_until(&self, made: Made<'_>, end: Timestamp) -> Result<(), Refusal> {
        let lasts = self.provider.lasts_until(made.provider_id, end, made.price);
        Ok(lasts.await?)
    }

    /// The way to the server at the address that it has now.
    async fn access_now(&self, made: Made<'_>) -> Access {
        // Without an answer the one from before stays, and ssh says whether it still leads there.
        let _ = self.find_again(made.id, made.provider_id).await;
        self.access(made.id)
    }

    /// A call from inside is an end only while the provider shows that it would take it.
    async fn ends_from_inside(&self, made: Made<'_>) -> Result<(), Refusal> {
        if self.provider.ends_from_inside(made.provider_id).await? {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::EndNotProved,
            format!(
                "{} does not show that server {} runs and can end itself",
                self.provider.name(),
                made.provider_id
            ),
            "Try again. If it stays, report it",
        ))
    }

    /// The text that the server runs at its first boot, in the form that the provider takes. It sets the end that
    /// sits inside. A provider whose end and whose form do not go together is refused, because nothing would
    /// set that end.
    pub(crate) fn boot_text(
        &self,
        id: &RecordId,
        keys: Option<&Keys>,
        end: Timestamp,
        is_copy: bool,
    ) -> Result<String, Refusal> {
        let Some(keys) = keys else {
            // Nothing of anyrig runs there before the first contact over the link, which sets the end.
            return Ok(String::new());
        };
        let (own_end, form) = (
            self.provider.abilities().own_end,
            self.provider.boots_with(),
        );
        match (own_end, form, self.provider.inside()) {
            (OwnEnd::ByCallFromInside, Boot::Shell, Some(inside)) => {
                Ok(anyrig_access::container_boot(id, keys, Some((end, inside))))
            }
            (OwnEnd::ByTimerInside, Boot::CloudConfig, _) => {
                Ok(anyrig_access::boot(id, keys, Some(end), is_copy))
            }
            (OwnEnd::ByProvider | OwnEnd::Never, Boot::CloudConfig, _) => {
                Ok(anyrig_access::boot(id, keys, None, is_copy))
            }
            (OwnEnd::ByProvider, Boot::Shell, _) => {
                Ok(anyrig_access::container_boot(id, keys, None))
            }
            _ => Err(self
                .provider
                .cannot("set the end of a server inside it")
                .into()),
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
