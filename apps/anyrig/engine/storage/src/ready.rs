//! From the provider's answer until a thing can be used.

use std::pin::pin;

use anyrig_access::{Access, LIMITS};
use anyrig_base::steps;
use anyrig_provider_contract::OwnEnd;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{KeptState, UseFor, What},
    record::Record,
};
use jiff::SignedDuration;

use crate::{Keeping, PAUSE, delete::Files, kept_of, not_kept, seen::Seen, thing::Shown};

impl Keeping<'_> {
    /// Takes a thing that the provider has made as far as it can go now. A bucket has to be closed to others before
    /// its first file. The other two are ready when the provider says so.
    pub(crate) async fn settle_making(
        &self,
        record: &mut Record,
        shown: Option<&Shown>,
    ) -> Result<(), Refusal> {
        let kept = kept_of(record)?;
        let id = kept
            .provider_id
            .clone()
            .ok_or_else(|| not_kept(&record.id))?;
        let asked_at = self.clock.now();
        if kept.what == What::Bucket {
            let date = kept.delete_on;
            let is_for_saves = kept.use_for == Some(UseFor::Saves);
            if !self.buckets()?.is_private(&id).await? {
                return Err(self.refuse_open_bucket(record).await);
            }
            if is_for_saves {
                // The next look asks again, and says what a person has to know about it.
                self.rule_for_saves(&id, record, date).await?;
            }
            self.keep(record, |kept| kept.state = KeptState::Ready)?;
            steps::reached("keep.ready");
            return Ok(());
        }
        let looked;
        let shown = match shown {
            Some(shown) => shown,
            None => {
                let (what, region) = (kept.what, kept.region.clone());
                let Some(found) = self.look(what, &region, &id).await? else {
                    return Ok(());
                };
                looked = found;
                &looked
            }
        };
        if shown.has_failed {
            return Err(self.refuse_failed(record).await);
        }
        if !shown.is_ready {
            return Ok(());
        }
        // A size that the provider does not say changes nothing, and never becomes 0.
        if let Some(bytes) = shown.bytes {
            self.write_size(
                record,
                Seen {
                    asked_at,
                    bytes,
                    at_least: false,
                },
            )?;
        }
        self.keep(record, |kept| kept.state = KeptState::Ready)?;
        steps::reached("keep.ready");
        Ok(())
    }

    /// Deletes what the provider has given up making. It never gets ready, and what there is of it can bill.
    async fn refuse_failed(&self, record: &mut Record) -> Refusal {
        let word = kept_of(record).map_or("thing", |kept| kept.what.word());
        let (left, fix) = match self.finish(record, Files::Stay).await {
            Ok(()) => (
                "What there was of it is deleted, so it costs nothing more".to_owned(),
                "Make it again. If that fails too, look for the reason in the provider's own console".to_owned(),
            ),
            Err(why) => (
                format!("Deleting what there is of it failed too: {}", why.message),
                format!("Delete it now: anyrig {word} rm {}", record.id),
            ),
        };
        let message = format!("The provider gave up making {word} {}. {left}", record.name);
        Refusal::new(Cause::NotHealthy, message, fix)
    }

    /// Waits until a snapshot or an image is ready, and no longer than `most`. It says whether it is.
    pub async fn wait_until_ready(
        &self,
        id: &RecordId,
        most: SignedDuration,
    ) -> Result<Record, Refusal> {
        let until = self.clock.now() + most;
        loop {
            let lock = self.lock(id)?;
            let Some(anyrig_store::Row::Sound(record)) = self.read(id)? else {
                return Err(not_kept(id));
            };
            let mut record = *record;
            if kept_of(&record)?.state == KeptState::Making {
                self.settle_making(&mut record, None).await?;
            }
            drop(lock);
            match kept_of(&record)?.state {
                KeptState::Ready => return Ok(record),
                KeptState::Wanted | KeptState::Making if self.clock.now() < until => {}
                KeptState::Wanted | KeptState::Making => {
                    let word = kept_of(&record)?.what.word();
                    return Err(Refusal::new(
                        Cause::CannotTell,
                        format!("The provider is still working on {word} {}", record.name),
                        format!("It goes on without anyrig. See how far it is: anyrig {word} ls"),
                    ));
                }
                KeptState::Ending | KeptState::Gone => {
                    return Err(Refusal::new(
                        Cause::NotFound,
                        format!("{} is gone", record.name),
                        "Make another one",
                    ));
                }
            }
            self.clock.sleep(PAUSE).await;
        }
    }

    /// Keeps the end of the server out of the copy of its disk.
    ///
    /// The disk holds the timer that turns the server off. A server from the copy would find it past its time at
    /// its first boot and turn itself off. So the timer moves to a place that no copy takes, and back again. The
    /// server has an end at every moment. Where the provider itself ends it, there is no timer.
    pub(crate) async fn without_its_timer<T>(
        &self,
        host: &Record,
        work: impl Future<Output = Result<T, Refusal>>,
    ) -> Result<T, Refusal> {
        let work = pin!(work);
        let access = Access::new(self.home, &host.id, LIMITS);
        if self.provider.abilities().own_end != OwnEnd::ByTimerInside {
            // What the system still holds in memory would not be in the copy.
            access.write_disk().await?;
            return work.await;
        }
        let end = host.server().and_then(|server| server.proved_end);
        let end = end.ok_or_else(|| not_kept(&host.id))?;
        access.hide_own_end(end).await?;
        steps::reached("keep.end-hidden");
        let made = work.await;
        // Whatever came of the copy, the timer goes back first.
        access.show_own_end(end).await?;
        let shown = access.own_end(self.clock).await?;
        steps::reached("keep.end-shown");
        // An end sits in whole seconds.
        if shown.duration_since(end).abs() > SignedDuration::from_secs(1) {
            return Err(Refusal::new(
                Cause::EndNotProved,
                format!(
                    "Server {} holds another end than before its copy",
                    host.name
                ),
                format!("End it: anyrig down {}", host.id),
            ));
        }
        made
    }

    /// Puts the timer of a server back that a killed program left in the place for a copy.
    pub(crate) async fn show_left_timer(&self, server: &RecordId) -> Result<(), Refusal> {
        if self.provider.abilities().own_end != OwnEnd::ByTimerInside {
            return Ok(());
        }
        let Some(anyrig_store::Row::Sound(record)) = self.read(server)? else {
            return Ok(());
        };
        let is_open = record.is_open();
        let end = record.server().and_then(|server| server.proved_end);
        let Some(end) = end.filter(|end| is_open && *end > self.clock.now()) else {
            return Ok(());
        };
        let _lock = self.lock(server)?;
        Access::new(self.home, server, LIMITS)
            .show_own_end(end)
            .await
    }
}
