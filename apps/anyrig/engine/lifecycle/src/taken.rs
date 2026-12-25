//! A server that its provider may take back: the watch for its warning, and why it is gone.

use anyrig_provider_contract::WhyGone;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    server::{Capacity, EndedHow},
    words::clean,
};

use crate::{Lifecycle, server_mut};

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

    /// Why a server is gone, once its provider has said that it is. It closes nothing, and a provider that does
    /// not say it leaves it unknown.
    pub(crate) async fn why_gone(&self, provider_id: &str) -> EndedHow {
        match self.provider.why_gone(provider_id).await {
            Ok(WhyGone::TakenBack) => EndedHow::TakenBack,
            Ok(WhyGone::Ended) => EndedHow::ByItself,
            Ok(WhyGone::CannotTell(_)) | Err(_) => EndedHow::NotKnown,
        }
    }

    /// Writes down the moment for which the provider has announced that it takes the server back. It changes no
    /// end and no money.
    pub fn keep_notice(&self, id: &RecordId, at: jiff::Timestamp) -> Result<(), Refusal> {
        let _lock = self.lock(id.as_str())?;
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
        let server = record.server().filter(|_| is_lost);
        let Some(id) = server.and_then(|server| server.provider_id.as_deref()) else {
            return why;
        };
        if self.why_gone(id).await != EndedHow::TakenBack {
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
