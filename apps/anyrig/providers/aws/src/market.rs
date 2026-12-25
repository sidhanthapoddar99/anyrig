//! What the account may start, where, what it has already paid for, and what it costs there over time.

use anyrig_provider_contract::{
    Beside, Failure, Market, Notice, PricePoint, Quota, Region, Reservation,
};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::{Aws, server::Id};

#[async_trait]
impl Market for Aws {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        Ok(self.caller.regions().await?)
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        Ok(self.caller.quotas(region).await?)
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        Ok(self.caller.reservations(region).await?)
    }

    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        let asked = self.caller.price_history(region, server_type, since);
        Ok(asked.await?)
    }

    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        Ok(self.caller.notice(Id::read(id)?).await?)
    }

    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        Ok(self.caller.beside(&self.prices, region).await?)
    }
}
