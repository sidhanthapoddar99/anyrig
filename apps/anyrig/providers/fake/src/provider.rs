//! The fake cloud behind the interface that every provider fills in.

use anyrig_provider_contract::{
    Abilities, Address, Failure, FailureKind, Machine, More, NoticeCheck, Offer, Order, OwnEnd,
    Provider, Seen, WhyGone,
};
use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::{
    Fake, NAME, REGION, TYPE,
    cloud::Cloud,
    trouble::{Operation, Trouble, lost_answer},
    types,
};

impl Fake {
    /// Runs one call, with whatever trouble waits for it.
    async fn call<T>(
        &self,
        on: Operation,
        act: impl FnOnce(&mut Cloud, Option<Trouble>) -> T + Send,
    ) -> Result<T, Failure> {
        let answer = self.with(|cloud| {
            let trouble = cloud.trouble(on)?;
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
    let now = Usd::from_micros(offer.price_per_hour.micros() / 3);
    Offer {
        capacity: Capacity::Spot,
        more: More {
            now_per_hour: Some(now),
            ..More::default()
        },
        ..offer
    }
}

#[async_trait]
impl Provider for Fake {
    fn name(&self) -> &'static str {
        NAME
    }

    fn abilities(&self) -> Abilities {
        Abilities {
            starts_and_ends: true,
            own_end: if self.with(|cloud| cloud.has_timers_inside) {
                OwnEnd::ByTimerInside
            } else {
                OwnEnd::ByProvider
            },
            end_moves: true,
            bills_after_own_end: self.with(|cloud| cloud.disks_stay),
            takes_keys: self.with(|cloud| !cloud.takes_no_keys),
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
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
                more: anyrig_provider_contract::More::default(),
            };
            let mut all: Vec<_> = types::all(cloud.rents_more)
                .into_iter()
                .map(offer)
                .collect();
            if cloud.spot.is_rented {
                all.extend(all.clone().into_iter().map(as_spot));
            }
            all
        })
        .await
    }

    async fn may_start(&self, _order: &Order) -> Result<(), Vec<Failure>> {
        let answer = self.call(Operation::MayStart, |_, _| ());
        answer.await.map_err(|failure| vec![failure])
    }

    fn usual_type(&self) -> Option<&'static str> {
        Some(TYPE)
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        let all = self
            .call(Operation::Everything, |cloud, _| cloud.everything())
            .await?;
        if region != REGION {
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

    async fn why_gone(&self, id: &str) -> Result<WhyGone, Failure> {
        self.call(Operation::IsGone, |cloud, _| cloud.why_gone(id))
            .await
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        if order.capacity == Capacity::Spot && self.with(|cloud| cloud.spot.has_none_left) {
            let what = "fake: no Spot server of that type is left";
            return Err(Failure::new(FailureKind::NoCapacity, what));
        }
        self.call(Operation::Start, |cloud, trouble| {
            cloud.start(order, trouble)
        })
        .await
    }

    async fn find(&self, tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        self.call(Operation::Find, |cloud, _| cloud.find(tag)).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.call(Operation::Look, |cloud, _| cloud.look(id)).await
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
            .await
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| {
            cloud.ends_when_off(id, parts)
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
        self.call(Operation::IsGone, |cloud, _| cloud.is_gone(id, parts))
            .await
    }
}
