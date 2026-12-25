//! Good manners towards a provider, around whichever one it is.
//!
//! Here stands what each call is made for, once for all providers. The calls of an account are counted before they go
//! out, and by that word a look leaves room for starts, and both leave room for ends.
//!
//! "Too many requests" means that the provider did not even look at the call, so asking again is safe. All programs of
//! this home hear of it at once and slow down together. Only what looks around waits for that: a call that a server's
//! end needs goes at once. A start is never made again, by no layer, because only a person asks for a second server.

mod market;
mod storage;
#[cfg(test)]
mod tests;

use std::{ffi::OsString, time::Duration};

use anyrig_base::{
    budget::{self, Purpose},
    manners::Manners,
    random,
};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Boot, Buckets, Does, Ends, Failure, FailureKind, Images, Inside,
    Machine, Market, NoticeCheck, Offer, Order, Provider, Registry, Seen, Tool, WhyGone, link,
};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::time::sleep;

/// The first pause before a call is made again. Each one after it is twice as long.
const PAUSE: Duration = Duration::from_millis(250);
/// The longest that somebody who only looks around waits for the others.
const AT_MOST: Duration = Duration::from_secs(if crate::HAS_FAKE { 2 } else { 20 });

pub(crate) struct Polite {
    pub(crate) inner: Box<dyn Provider>,
    pub(crate) manners: Manners,
    /// How long one call is made again while there are too many. An adapter that does this by itself needs no
    /// more of it here.
    pub(crate) patience: Duration,
}

impl Polite {
    /// Waits until everybody may look around again. When that takes too long it is the provider's refusal, and it
    /// comes at once: an answer from before is then better than none.
    async fn looks_around(&self) -> Result<(), Failure> {
        let mut waited = Duration::ZERO;
        loop {
            let rest = self.manners.rest();
            if rest.is_zero() {
                return Ok(());
            }
            if waited + rest > AT_MOST {
                let what = format!(
                    "{} asked anyrig to slow down, and looking around waits until that is over",
                    self.name()
                );
                return Err(Failure::new(FailureKind::RateLimited, what));
            }
            sleep(rest).await;
            waited += rest;
        }
    }
}

/// Makes this call for this purpose, and makes it again while the provider says that there are too many.
macro_rules! again {
    ($self:ident, $its:expr, $purpose:ident, $method:ident ( $($argument:expr),* )) => {{
        let (mut pause, mut waited) = (PAUSE, Duration::ZERO);
        loop {
            let call = $its.$method($($argument),*);
            let answer = budget::with(Purpose::$purpose, call).await;
            match answer {
                Err(failure) if failure.kind == FailureKind::RateLimited => {
                    $self.manners.slow_down();
                    if waited >= $self.patience {
                        break Err(failure);
                    }
                }
                answer => break answer,
            }
            // Programs that were refused together do not come back together.
            let part = random::bytes::<1>().map_or(255, |[byte]| byte);
            let now = pause / 2 + pause.mul_f64(f64::from(part) / 510.0);
            sleep(now).await;
            waited += now;
            pause = (pause * 2).min(Duration::from_secs(8));
        }
    }};
}
use again;

#[async_trait]
impl Provider for Polite {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn profile(&self) -> Option<&str> {
        self.inner.profile()
    }

    fn abilities(&self) -> Abilities {
        self.inner.abilities()
    }

    async fn account_id(&self) -> Result<String, Failure> {
        again!(self, self.inner, End, account_id())
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.looks_around().await?;
        again!(self, self.inner, Look, offers(region))
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.looks_around().await?;
        again!(self, self.inner, Look, offers_anew(region))
    }

    async fn offers_with_disk(&self, region: &str, gib: u32) -> Result<Vec<Offer>, Failure> {
        self.looks_around().await?;
        again!(self, self.inner, Look, offers_with_disk(region, gib))
    }

    /// A start waits for it, so it does not stand behind those who only look around.
    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        let _ = self.looks_around().await;
        again!(
            self,
            self.inner,
            Change,
            offers_of(region, server_type, disk_gib)
        )
    }

    /// It goes out once, whichever provider it is and however patient the rest is. Some count each start that they
    /// refuse too, and asking on and on is what gets an account blocked.
    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        // It waits a little for the others. A server that somebody asked for is not refused because of them.
        let _ = self.looks_around().await;
        let started = budget::with(Purpose::Change, self.inner.start(order)).await;
        if let Err(failure) = &started
            && failure.kind == FailureKind::RateLimited
        {
            self.manners.slow_down();
        }
        started
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.looks_around().await.map_err(|failure| vec![failure])?;
        budget::with(Purpose::Change, self.inner.may_start(order)).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        self.inner.usual_type()
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        self.looks_around().await?;
        again!(self, self.inner, Look, everything(region))
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        again!(self, self.inner, End, find(tag, region))
    }

    async fn may_still_come(&self, tag: &RecordId, region: &str) -> Result<bool, Failure> {
        again!(self, self.inner, End, may_still_come(tag, region))
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        again!(self, self.inner, End, look(id))
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        again!(self, self.inner, End, address(id))
    }

    fn address_moves(&self) -> bool {
        self.inner.address_moves()
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        again!(self, self.inner, End, prove_end(id))
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        again!(self, self.inner, End, move_end(id, end))
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        again!(self, self.inner, End, ends_when_off(id, parts))
    }

    fn inside(&self) -> Option<Inside> {
        self.inner.inside()
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        again!(self, self.inner, End, ends_from_inside(id))
    }

    async fn lasts_until(&self, id: &str, end: Timestamp, most: Usd) -> Result<(), Failure> {
        again!(self, self.inner, End, lasts_until(id, end, most))
    }

    async fn note_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        again!(self, self.inner, End, note_end(id, end))
    }

    fn boots_with(&self) -> Boot {
        self.inner.boots_with()
    }

    fn ends(&self) -> Ends {
        self.inner.ends()
    }

    fn moves_before(&self) -> SignedDuration {
        self.inner.moves_before()
    }

    fn offers_stay(&self) -> SignedDuration {
        self.inner.offers_stay()
    }

    fn is_strangers_machine(&self) -> bool {
        self.inner.is_strangers_machine()
    }

    fn stands_still_when_taken(&self) -> bool {
        self.inner.stands_still_when_taken()
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        self.inner.notice_check()
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        again!(self, self.inner, Look, why_gone(id))
    }

    async fn look_many(&self, region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        self.looks_around().await?;
        again!(self, self.inner, Look, look_many(region, ids))
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        again!(self, self.inner, End, mark_proved(id))
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        again!(self, self.inner, End, end(id, parts))
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        again!(self, self.inner, End, is_gone(id, parts, since))
    }

    fn tool(&self, region: Option<&str>) -> Option<Tool> {
        self.inner.tool(region)
    }

    fn does(&self, words: &[OsString]) -> Does {
        self.inner.does(words)
    }

    fn billing(&self) -> Option<&dyn Billing> {
        self.inner.billing().map(|_| self as &dyn Billing)
    }

    fn market(&self) -> Option<&dyn Market> {
        self.inner.market().map(|_| self as &dyn Market)
    }

    fn buckets(&self) -> Option<&dyn Buckets> {
        self.inner.buckets().map(|_| self as &dyn Buckets)
    }

    fn images(&self) -> Option<&dyn Images> {
        self.inner.images().map(|_| self as &dyn Images)
    }

    fn registry(&self) -> Option<&dyn Registry> {
        self.inner.registry().map(|_| self as &dyn Registry)
    }

    async fn link(&self, id: &str) -> Result<Option<Box<dyn link::Link>>, Failure> {
        again!(self, self.inner, End, link(id))
    }

    fn identity(&self) -> link::Identity {
        self.inner.identity()
    }

    fn limits(&self) -> link::Limits {
        self.inner.limits()
    }

    fn sign_in(&self) -> Option<link::SignIn> {
        self.inner.sign_in()
    }

    async fn blocked(&self) -> Result<Option<link::Blocked>, Failure> {
        again!(self, self.inner, Change, blocked())
    }

    async fn unblock(&self, seen: &link::Blocked) -> Result<(), Failure> {
        again!(self, self.inner, Change, unblock(seen))
    }

    fn cannot(&self, what: &str) -> Failure {
        self.inner.cannot(what)
    }
}
