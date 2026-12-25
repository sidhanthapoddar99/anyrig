//! The fake cloud behind the interface that every provider fills in.

use anyrig_provider_contract::{
    Abilities, Address, Failure, Machine, Offer, Order, OwnEnd, Provider,
};
use anyrig_types::{id::RecordId, money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::{
    Fake, NAME, PRICE, REGION, TYPE,
    cloud::Cloud,
    trouble::{Operation, Trouble, lost_answer},
};

impl Fake {
    /// Runs one call, with whatever trouble waits for it.
    fn call<T>(
        &self,
        on: Operation,
        act: impl FnOnce(&mut Cloud, Option<Trouble>) -> T,
    ) -> Result<T, Failure> {
        self.with(|cloud| {
            let trouble = cloud.trouble(on)?;
            let result = act(cloud, trouble);
            if trouble.is_some_and(Trouble::loses_answer) {
                Err(lost_answer())
            } else {
                Ok(result)
            }
        })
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
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.call(Operation::Offers, |cloud, _| {
            let times = if cloud.is_dearer { 2 } else { 1 };
            let offer = Offer {
                server_type: TYPE.to_owned(),
                region: REGION.to_owned(),
                capacity: Capacity::OnDemand,
                price_per_hour: Usd::from_micros(PRICE.micros() * times),
            };
            if region == REGION {
                vec![offer]
            } else {
                Vec::new()
            }
        })
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.call(Operation::Start, |cloud, trouble| {
            cloud.start(order, trouble)
        })
    }

    async fn find(&self, tag: &RecordId, _region: &str) -> Result<Vec<Machine>, Failure> {
        self.call(Operation::Find, |cloud, _| cloud.find(tag))
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.call(Operation::Look, |cloud, _| cloud.look(id))
    }

    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.call(Operation::Address, |cloud, _| {
            cloud.door_of(id).map(|door| door.address())
        })
    }

    async fn prove_end(&self, id: &str) -> Result<Option<Timestamp>, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| cloud.end_of(id))
    }

    async fn move_end(&self, id: &str, end: Timestamp) -> Result<(), Failure> {
        self.call(Operation::MoveEnd, |cloud, _| cloud.move_end(id, end))
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        self.call(Operation::ProveEnd, |cloud, _| {
            cloud.ends_when_off(id, parts)
        })
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.call(Operation::MarkProved, |cloud, _| cloud.mark_proved(id))
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.call(Operation::End, |cloud, trouble| {
            cloud.end(id, parts, trouble)
        })
    }

    async fn is_gone(
        &self,
        id: &str,
        parts: &[String],
        _since: Timestamp,
    ) -> Result<bool, Failure> {
        self.call(Operation::IsGone, |cloud, _| cloud.is_gone(id, parts))
    }
}
