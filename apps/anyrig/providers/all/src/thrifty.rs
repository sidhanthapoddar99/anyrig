//! Every call to a provider, with what it is made for.
//!
//! One place says it for all providers, because whether a call may wait is a rule about money: what a server's end
//! needs never waits for the plan of calls, a start waits for some of it, and whoever only looks waits first.
//!
//! A provider that knows the limit of each of its own requests counts them itself. For the others one question of
//! the engine is counted as one call here.

mod market;

use anyrig_base::{
    budget::{self, Budget, Purpose},
    clock::Clock,
};
use anyrig_provider_contract::{
    Abilities, Address, Billing, Boot, Buckets, Direct, Ends, Failure, FailureKind, Images, Inside,
    Machine, Market, NoticeCheck, Offer, Order, Provider, Registry, Seen, WhyGone,
};
use anyrig_types::id::RecordId;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use crate::limits::{Kind, bucket};

/// The limits here are for a whole account, and which region a call goes to is only known to the provider. To count
/// all regions as one is more polite than it has to be.
const EVERYWHERE: &str = "all regions";

pub(crate) struct Thrifty {
    pub(crate) inner: Box<dyn Provider>,
    pub(crate) calls: Budget,
    pub(crate) clock: Box<dyn Clock>,
}

/// An answer that can say that there were too many calls.
trait Refuses {
    fn is_too_many(&self) -> bool;
}

impl<T> Refuses for Result<T, Failure> {
    fn is_too_many(&self) -> bool {
        self.as_ref()
            .is_err_and(|why| why.kind == FailureKind::RateLimited)
    }
}

impl<T> Refuses for Result<T, Vec<Failure>> {
    fn is_too_many(&self) -> bool {
        let is_so = |why: &Failure| why.kind == FailureKind::RateLimited;
        self.as_ref().is_err_and(|all| all.iter().any(is_so))
    }
}

impl Thrifty {
    /// Makes one call for this purpose, once it is its turn.
    async fn call<T: Refuses>(
        &self,
        purpose: Purpose,
        kind: Kind,
        work: impl Future<Output = T>,
    ) -> T {
        budget::with(purpose, async {
            let bucket = bucket(self.inner.name(), kind);
            if let Some(bucket) = &bucket {
                self.calls.spend(&*self.clock, EVERYWHERE, bucket, 1).await;
            }
            let answer = work.await;
            if let Some(bucket) = &bucket
                && answer.is_too_many()
            {
                self.calls
                    .told_too_many(&*self.clock, EVERYWHERE, bucket)
                    .await;
            }
            answer
        })
        .await
    }
}

#[async_trait]
impl Provider for Thrifty {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn profile(&self) -> Option<&str> {
        self.inner.profile()
    }

    fn abilities(&self) -> Abilities {
        self.inner.abilities()
    }

    /// An end asks this first, so it waits for nothing either.
    async fn account_id(&self) -> Result<String, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.account_id())
            .await
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.call(Purpose::Look, Kind::Read, self.inner.offers(region))
            .await
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.call(Purpose::Change, Kind::Change, self.inner.start(order))
            .await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.call(Purpose::Change, Kind::Read, self.inner.may_start(order))
            .await
    }

    fn usual_type(&self) -> Option<&'static str> {
        self.inner.usual_type()
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        self.call(Purpose::Look, Kind::Read, self.inner.everything(region))
            .await
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.find(tag, region))
            .await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.look(id))
            .await
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.address(id))
            .await
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.prove_end(id))
            .await
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.call(Purpose::End, Kind::Change, self.inner.move_end(id, end))
            .await
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        let work = self.inner.ends_when_off(id, parts);
        self.call(Purpose::End, Kind::Read, work).await
    }

    fn inside(&self) -> Option<Inside> {
        self.inner.inside()
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        self.call(Purpose::End, Kind::Read, self.inner.ends_from_inside(id))
            .await
    }

    fn boots_with(&self) -> Boot {
        self.inner.boots_with()
    }

    fn ends(&self) -> Ends {
        self.inner.ends()
    }

    fn offers_stay(&self) -> SignedDuration {
        self.inner.offers_stay()
    }

    fn is_strangers_machine(&self) -> bool {
        self.inner.is_strangers_machine()
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        self.inner.notice_check()
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        self.call(Purpose::Look, Kind::Read, self.inner.why_gone(id))
            .await
    }

    /// Whatever this look leaves open is asked again for each server, and those questions wait for nothing.
    async fn look_many(&self, region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        let work = self.inner.look_many(region, ids);
        self.call(Purpose::Look, Kind::Read, work).await
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.call(Purpose::End, Kind::Change, self.inner.mark_proved(id))
            .await
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.call(Purpose::End, Kind::End, self.inner.end(id, parts))
            .await
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        let work = self.inner.is_gone(id, parts, since);
        self.call(Purpose::End, Kind::Read, work).await
    }

    fn billing(&self) -> Option<&dyn Billing> {
        self.inner.billing().map(|_| self as &dyn Billing)
    }

    fn market(&self) -> Option<&dyn Market> {
        self.inner.market().map(|_| self as &dyn Market)
    }

    /// What is kept, images and work without ssh have calls that end something or carry a person's files, so none
    /// of them is held back here.
    fn buckets(&self) -> Option<&dyn Buckets> {
        self.inner.buckets()
    }

    fn images(&self) -> Option<&dyn Images> {
        self.inner.images()
    }

    fn registry(&self) -> Option<&dyn Registry> {
        self.inner.registry()
    }

    fn direct(&self) -> Option<&dyn Direct> {
        self.inner.direct()
    }
}
