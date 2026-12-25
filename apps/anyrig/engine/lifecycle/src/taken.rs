//! A server that its provider may take back: the watch for its warning, and why it is gone.

use std::time::Duration;

use anyrig_provider_contract::WhyGone;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{Capacity, EndedHow, Server},
    words::clean,
};
use jiff::Timestamp;

use crate::{Lifecycle, server_mut};

/// How long a provider may take to say why a server is gone. Nothing waits for that longer than for the end itself.
const A_REASON: Duration = Duration::from_secs(10);

impl Lifecycle<'_> {
    /// Puts the watch for the provider's warning on a server whose end is proved, and writes down whether it is
    /// there. Without one the server is as good as before, so that never ends it.
    pub(crate) async fn watch_for_notice(&self, record: &mut Record) {
        if record.server().map(|server| server.capacity) != Some(Capacity::Spot) {
            return;
        }
        let gives_notice = match self.provider.notice_check() {
            Some(check) => {
                let access = self.access(&record.id);
                access.watch_for_notice(&check).await.is_ok()
            }
            None => false,
        };
        // Without this line a screen says less, and that is no reason to end a server that is in order.
        let _ = self.keep(record, |server| {
            server.taking.gives_notice = Some(gives_notice);
        });
    }

    /// How a server that nobody here ended came to its end, once its provider has said that it runs no more. It closes
    /// nothing and counts no money.
    pub(crate) async fn how_it_ended(&self, server: &Server, provider_id: &str) -> EndedHow {
        let why = self.why_gone(provider_id).await;
        let end = server.proved_end.unwrap_or(server.reserved_end);
        match why {
            Some(WhyGone::TakenBack) => EndedHow::TakenBack,
            _ if self.clock.now() < end => EndedHow::WentEarly,
            Some(WhyGone::Ended) => EndedHow::ByItself,
            // Nobody takes back one on demand, so past its end only that end is left.
            _ if server.capacity == Capacity::OnDemand => EndedHow::ByItself,
            _ => EndedHow::NotKnown,
        }
    }

    pub(crate) async fn was_taken_back(&self, provider_id: &str) -> bool {
        self.why_gone(provider_id).await == Some(WhyGone::TakenBack)
    }

    /// Nothing when the provider gives no answer. The record closes without a reason then, because it changes no
    /// money.
    async fn why_gone(&self, provider_id: &str) -> Option<WhyGone> {
        let why = async { Ok(self.provider.why_gone(provider_id).await?) };
        self.in_time(A_REASON, why).await.ok()
    }

    /// Writes down the moment for which the provider has announced that it takes the server back. It changes no
    /// end and no money.
    pub async fn keep_notice(&self, id: &RecordId, at: Timestamp) -> Result<(), Refusal> {
        let _lock = self.lock(id.as_str()).await?;
        let Some(anyrig_store::Row::Sound(mut record)) = self.store.get(id)? else {
            return Ok(());
        };
        if !record.is_open() || server_mut(&mut record)?.taking.notice == Some(at) {
            return Ok(());
        }
        self.keep(&mut record, |server| server.taking.notice = Some(at))
    }

    /// The refusal of work whose connection broke, once more with the true reason when the provider says that it
    /// took the server back meanwhile.
    pub async fn or_taken_back(&self, record: &Record, why: Refusal) -> Refusal {
        let is_lost = matches!(why.cause, Cause::ConnectionLost | Cause::NoConnection);
        let is_spot = |server: &&Server| is_lost && server.capacity == Capacity::Spot;
        let server = record.server().filter(is_spot);
        let Some(id) = server.and_then(|server| server.provider_id.as_deref()) else {
            return why;
        };
        if !self.was_taken_back(id).await {
            return why;
        }
        Refusal::new(
            Cause::TakenBack,
            format!(
                "{} was taken back by its provider, and what ran on it ended with it",
                clean(&record.name)
            ),
            "Start another one with --capacity on-demand, or let a background job save its work and go on: \
             anyrig jobs start --help",
        )
    }
}
