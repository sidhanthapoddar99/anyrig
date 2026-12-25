//! The fake cloud behind the interface that every provider fills in.

use std::ffi::OsString;

use anyrig_provider_contract::{
    Abilities, Address, Billing, Boot, Buckets, Does, Ends, Failure, FailureKind, Images, Inside,
    Machine, Market, More, NoticeCheck, Offer, Order, OwnEnd, Provider, Registry, Seen, Tool,
    WhyGone,
    link::{self, Identity, Link, SignIn},
};
use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use crate::{
    Fake, NAME, REGION, TYPE,
    cloud::Cloud,
    container::CALLS,
    trouble::{Operation, Trouble, lost_answer},
    types,
};

impl Fake {
    /// Runs one call, with whatever trouble waits for it.
    pub(crate) async fn call<T>(
        &self,
        on: Operation,
        act: impl FnOnce(&mut Cloud, Option<Trouble>) -> T + Send,
    ) -> Result<T, Failure> {
        self.spend(on).await;
        let answer = self.with(|cloud| {
            let trouble = cloud.trouble(on)?;
            cloud.allowance.allows(cloud.now, on)?;
            if trouble == Some(Trouble::NeverAnswers) {
                return Ok(None);
            }
            let result = act(cloud, trouble);
            if trouble.is_some_and(Trouble::loses_answer) {
                Err(lost_answer())
            } else {
                Ok(Some(result))
            }
        });
        match answer.transpose() {
            Some(answer) => answer,
            None => std::future::pending().await,
        }
    }
}

/// The same server for a third of the price right now, and for no more than its price on demand.
fn as_spot(offer: Offer) -> Offer {
    let now = types::as_spot(offer.price_per_hour);
    Offer {
        capacity: Capacity::Spot,
        more: More {
            now_per_hour: Some(now),
            ..offer.more
        },
        ..offer
    }
}

#[async_trait]
impl Provider for Fake {
    fn name(&self) -> &'static str {
        NAME
    }

    fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: self.with(|cloud| {
                if cloud.is_linked || cloud.market.is_some() {
                    OwnEnd::ByCallFromInside
                } else if cloud.has_timers_inside {
                    OwnEnd::ByTimerInside
                } else {
                    OwnEnd::ByProvider
                }
            }),
            end_moves: true,
            bills_after_own_end: self.with(|cloud| cloud.disks_stay),
            takes_keys: self.with(|cloud| !cloud.takes_no_keys && !cloud.is_linked),
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        self.has_signed_in()?;
        self.call(Operation::Account, |cloud, _| cloud.account_id.clone())
            .await
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.call(Operation::Offers, |cloud, _| {
            let times = if cloud.is_dearer { 2 } else { 1 };
            if region != REGION {
                return Vec::new();
            }
            let offer = |kind: types::Kind| Offer {
                server_type: kind.name.to_owned(),
                region: REGION.to_owned(),
                capacity: Capacity::OnDemand,
                price_per_hour: Usd::from_micros(kind.price.micros() * times),
                specs: kind.specs,
                as_of: cloud.now,
                more: cloud.more(kind.price.micros() * times),
            };
            let mut all: Vec<_> = types::all(cloud.rents_more)
                .into_iter()
                .filter(|kind| !cloud.is_taken(kind.name))
                .map(offer)
                .collect();
            if cloud.spot.is_rented {
                all.extend(all.clone().into_iter().map(as_spot));
            }
            all
        })
        .await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        let answer = self.call(Operation::MayStart, |cloud, _| {
            let limits = cloud.held_ends.map(|its| its.first(cloud.now, order.end));
            limits.transpose().map(|_| ())
        });
        let answer = answer.await.and_then(|answer| answer);
        answer.map_err(|failure| vec![failure])
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(TYPE)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        let all = self
            .call(Operation::Everything, |cloud, _| cloud.everything())
            .await?;
        let has_no_regions = |cloud: &mut Cloud| cloud.market.is_some_and(|it| it.has_no_regions);
        if region != REGION && !self.with(has_no_regions) {
            let what = format!("fake: there is no region {region}");
            return Err(Failure::new(FailureKind::WrongRegion, what));
        }
        Ok(all)
    }

    fn notice_check(&self) -> Option<NoticeCheck> {
        self.with(|cloud| cloud.spot.is_rented)
            .then_some(NoticeCheck {
                check: "[ -s /etc/anyrig-fake-notice ] || exit 1; cat /etc/anyrig-fake-notice",
                every: std::time::Duration::from_secs(1),
            })
    }

    fn stands_still_when_taken(&self) -> bool {
        self.with(|cloud| cloud.market.is_some())
    }

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        self.call(Operation::WhyGone, |cloud, _| cloud.why_gone(id))
            .await
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        if order.capacity == Capacity::Spot && self.with(|cloud| cloud.spot.has_none_left) {
            let what = "fake: no Spot server of that type is left";
            return Err(Failure::new(FailureKind::NoCapacity, what));
        }
        let beside = self.beside();
        self.call(Operation::Start, |cloud, trouble| {
            let running = cloud.running_of(&order.server_type);
            cloud.allowance.may_start(&order.server_type, running)?;
            let machine = cloud.start(order, &beside, trouble);
            if let Ok(machine) = &machine
                && cloud.is_linked
                && trouble != Some(Trouble::NoAddress)
            {
                self.machine(&machine.id).make();
            }
            machine
        })
        .await?
    }

    async fn find(&self, tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        self.call(Operation::Find, |cloud, _| cloud.find(tag)).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.call(Operation::Look, |cloud, _| cloud.look(id)).await
    }

    async fn look_many(&self, _region: &str, ids: &[String]) -> Result<Vec<Machine>, Failure> {
        self.call(Operation::LookMany, |cloud, _| cloud.look_many(ids))
            .await
    }

    fn market(&self) -> Option<&dyn Market> {
        Some(self)
    }

    async fn may_still_come(&self, _tag: &RecordId, _region: &str) -> Result<bool, Failure> {
        self.call(Operation::MayStillCome, |cloud, _| cloud.is_start_open)
            .await
    }

    async fn link(&self, id: &str) -> Result<Option<Box<dyn Link>>, Failure> {
        let is_there = self.call(Operation::Link, |cloud, _| {
            cloud.is_linked && cloud.look(id).is_some()
        });
        let is_there = is_there.await? && self.machine(id).is_there();
        Ok(is_there.then(|| self.link_to(id)))
    }

    fn identity(&self) -> Identity {
        if self.is_linked() {
            Identity::ByProvider
        } else {
            Identity::HostKey
        }
    }

    fn limits(&self) -> link::Limits {
        self.its_limits()
    }

    fn sign_in(&self) -> Option<SignIn> {
        self.is_linked().then(|| self.its_sign_in())
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.call(Operation::Address, |cloud, _| {
            cloud.door_of(id).map(|door| door.address())
        })
        .await
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| cloud.end_of(id))
            .await
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.call(Operation::MoveEnd, |cloud, _| cloud.move_end(id, end))
            .await?
    }

    fn ends(&self) -> Ends {
        let limits = self.with(|cloud| cloud.held_ends);
        limits.map_or(Ends::ANY, |limits| limits.ends)
    }

    fn moves_before(&self) -> SignedDuration {
        let limits = self.with(|cloud| cloud.held_ends);
        limits.map_or(SignedDuration::ZERO, |limits| limits.moves_before)
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| {
            cloud.ends_when_off(id, parts)
        })
        .await
    }

    fn is_strangers_machine(&self) -> bool {
        self.with(|cloud| cloud.market.is_some())
    }

    fn address_moves(&self) -> bool {
        self.with(|cloud| cloud.market.is_some())
    }

    fn boots_with(&self) -> Boot {
        if self.with(|cloud| cloud.market.is_some()) {
            Boot::Shell
        } else {
            Boot::CloudConfig
        }
    }

    fn inside(&self) -> Option<Inside> {
        if self.is_linked() {
            return Some(crate::link::INSIDE);
        }
        self.with(|cloud| cloud.market.map(|_| CALLS))
    }

    async fn ends_from_inside(&self, id: &str) -> Result<bool, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| {
            if cloud.is_linked {
                !cloud.disks_stay && cloud.look(id).is_some()
            } else {
                cloud.can_call(id)
            }
        })
        .await
    }

    async fn lasts_until(&self, id: &str, end: Timestamp, most: Usd) -> Result<(), Failure> {
        let lasts = |cloud: &mut Cloud, _| cloud.lasts(id, end, most);
        self.call(Operation::LastsUntil, lasts).await?
    }

    async fn note_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.call(Operation::NoteEnd, |cloud, _| {
            if cloud.market.is_some() {
                cloud.note_end(id, end);
            }
        })
        .await
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.call(Operation::MarkProved, |cloud, _| cloud.mark_proved(id))
            .await
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.call(Operation::End, |cloud, trouble| {
            cloud.end(id, parts, trouble)
        })
        .await
    }

    async fn is_gone(
        &self,
        id: &str,
        parts: &[String],
        _since: Timestamp,
    ) -> Result<bool, Failure> {
        if self.with(|cloud| cloud.quiet.iter().any(|one| one == id)) {
            std::future::pending::<()>().await;
        }
        self.call(Operation::IsGone, |cloud, _| cloud.is_gone(id, parts))
            .await
    }

    fn tool(&self, region: Option<&str>) -> Option<Tool> {
        let region = region.unwrap_or("its-own");
        Some(Tool {
            program: "fake-cloud",
            before: vec!["--in".to_owned(), region.to_owned()],
            variables: "FAKE_CLOUD_",
            kept: &["FAKE_CLOUD_CONFIG"],
            set: &[("FAKE_CLOUD_ASKS", "no")],
            install: "nowhere",
        })
    }

    fn billing(&self) -> Option<&dyn Billing> {
        Some(self)
    }

    fn does(&self, words: &[OsString]) -> Does {
        match words.first().and_then(|word| word.to_str()) {
            Some("rent") => Does::Starts,
            Some("list") => Does::StartsNothing,
            Some("--in") => Does::ChoosesAnother,
            _ => Does::CannotTell,
        }
    }

    fn buckets(&self) -> Option<&dyn Buckets> {
        Some(self)
    }

    fn images(&self) -> Option<&dyn Images> {
        Some(self)
    }

    fn registry(&self) -> Option<&dyn Registry> {
        Some(self)
    }
}
