//! The provider of AWS, with the troubles that a test makes in the fake cloud. So the tests of the engine run over
//! it as they do over the fake.

use anyrig_aws::Aws;
use anyrig_fake::{Fake, Operation, Trouble};
use anyrig_provider_contract::{
    Abilities, Address, Failure, Machine, Offer, Order, Provider, Seen,
};
use anyrig_types::id::RecordId;
use async_trait::async_trait;
use jiff::Timestamp;

pub struct Through {
    pub fake: Fake,
    pub aws: Aws,
}

impl Through {
    /// What no stand-in can show in an answer: a network that is down before the request leaves, and an AWS
    /// that is busy for longer than anybody waits. Everything else goes wrong in the stand-in itself.
    fn at_once(&self, on: Operation) -> Result<(), Failure> {
        let which = |trouble| matches!(trouble, Trouble::Offline | Trouble::TooManyRequests);
        self.fake.next_failure(on, which).map_or(Ok(()), Err)
    }

    /// The same for a question that AWS takes under one name for several of these. It changes nothing, so any
    /// trouble is only the missing answer.
    fn any(&self, on: Operation) -> Result<(), Failure> {
        self.fake.next_failure(on, |_| true).map_or(Ok(()), Err)
    }
}

#[async_trait]
impl Provider for Through {
    /// The name in the records of the tests.
    fn name(&self) -> &'static str {
        self.fake.name()
    }

    fn profile(&self) -> Option<&str> {
        self.aws.profile()
    }

    /// Those of AWS, but for what a test changed in the fake: a cloud that takes no keys, or one whose disks
    /// stay.
    fn abilities(&self) -> Abilities {
        let fake = self.fake.abilities();
        Abilities {
            takes_keys: fake.takes_keys,
            bills_after_own_end: fake.bills_after_own_end,
            ..self.aws.abilities()
        }
    }

    async fn account_id(&self) -> Result<String, Failure> {
        self.at_once(Operation::Account)?;
        self.aws.account_id().await
    }

    async fn offers(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.any(Operation::Offers)?;
        self.aws.offers(region).await
    }

    async fn offers_anew(&self, region: &str) -> Result<Vec<Offer>, Failure> {
        self.any(Operation::Offers)?;
        self.aws.offers_anew(region).await
    }

    async fn offers_with_disk(&self, region: &str, gib: u32) -> Result<Vec<Offer>, Failure> {
        self.any(Operation::Offers)?;
        self.aws.offers_with_disk(region, gib).await
    }

    async fn offers_of(
        &self,
        region: &str,
        server_type: &str,
        disk_gib: Option<u32>,
    ) -> Result<Vec<Offer>, Failure> {
        self.any(Operation::Offers)?;
        self.aws.offers_of(region, server_type, disk_gib).await
    }

    async fn start(&self, order: &Order) -> Result<Machine, Failure> {
        self.at_once(Operation::Start)?;
        self.aws.start(order).await
    }

    async fn may_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        self.aws.may_start(order).await
    }

    fn usual_type(&self) -> Option<&'static str> {
        self.aws.usual_type()
    }

    async fn everything(&self, region: &str) -> Result<Vec<Seen>, Failure> {
        self.aws.everything(region).await
    }

    async fn find(&self, tag: &RecordId, region: &str) -> Result<Vec<Machine>, Failure> {
        self.at_once(Operation::Find)?;
        self.aws.find(tag, region).await
    }

    async fn look(&self, id: &str) -> Result<Option<Machine>, Failure> {
        self.any(Operation::Look)?;
        self.aws.look(id).await
    }

    /// The user and the port are those of a test's own ssh, and every real server has the same.
    async fn address(&self, id: &str) -> Result<Option<Address>, Failure> {
        self.any(Operation::Address)?;
        let Some(address) = self.aws.address(id).await? else {
            return Ok(None);
        };
        let held = self.fake.held().into_iter().find(|held| held.id == id);
        let door = held.and_then(|held| held.address);
        Ok(door.map(|door| Address {
            host: address.host,
            ..door
        }))
    }

    async fn ends_when_off(&self, id: &str, parts: &[String]) -> Result<bool, Failure> {
        self.at_once(Operation::ProveEnd)?;
        self.aws.ends_when_off(id, parts).await
    }

    async fn mark_proved(&self, id: &str) -> Result<(), Failure> {
        self.at_once(Operation::MarkProved)?;
        self.aws.mark_proved(id).await
    }

    async fn end(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        self.at_once(Operation::End)?;
        self.aws.end(id, parts).await
    }

    async fn is_gone(&self, id: &str, parts: &[String], since: Timestamp) -> Result<bool, Failure> {
        self.any(Operation::IsGone)?;
        self.aws.is_gone(id, parts, since).await
    }
}
