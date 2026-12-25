//! What the account may have at the fake cloud, and what it has paid for already.

use anyrig_provider_contract::{
    Failure, FailureKind, Market, Notice, PricePoint, Provider, Quota, Region, Reservation,
};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::{Fake, Operation, REGION};

/// There is only the one region.
fn known(region: &str) -> Result<(), Failure> {
    if region == REGION {
        return Ok(());
    }
    let what = format!("fake: there is no region {region}");
    Err(Failure::new(FailureKind::WrongRegion, what))
}

#[async_trait]
impl Market for Fake {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        Ok(vec![Region {
            name: REGION.to_owned(),
            place: None,
            country: None,
            at: None,
            is_on: Some(true),
        }])
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        known(region)?;
        self.call(Operation::Quotas, |cloud, _| cloud.quotas())
            .await?
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        known(region)?;
        self.call(Operation::Reservations, |cloud, _| cloud.reservations())
            .await?
    }

    async fn price_history(
        &self,
        _region: &str,
        _server_type: &str,
        _since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        Err(self.cannot("say what a server cost before"))
    }

    async fn notice(&self, _id: &str) -> Result<Notice, Failure> {
        Err(self.cannot("say whether it takes a server back"))
    }
}
