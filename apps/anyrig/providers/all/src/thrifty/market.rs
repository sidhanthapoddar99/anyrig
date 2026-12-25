//! What an account may have and what it paid for. All of it is only looked at.

use anyrig_base::budget::Purpose;
use anyrig_provider_contract::{
    Balance, Beside, Bill, Billing, Failure, Market, Notice, PricePoint, Quota, Region, Reservation,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};

use super::Thrifty;
use crate::limits::Kind;

impl Thrifty {
    fn its_market(&self) -> Result<&dyn Market, Failure> {
        let market = self.inner.market();
        market.ok_or_else(|| self.inner.cannot("say what the account may start"))
    }

    fn its_billing(&self) -> Result<&dyn Billing, Failure> {
        let billing = self.inner.billing();
        billing.ok_or_else(|| self.inner.cannot("say what the account paid"))
    }

    async fn look<T: Send>(
        &self,
        work: impl Future<Output = Result<T, Failure>> + Send,
    ) -> Result<T, Failure> {
        self.call(Purpose::Look, Kind::Read, work).await
    }
}

#[async_trait]
impl Market for Thrifty {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        self.look(self.its_market()?.regions()).await
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        self.look(self.its_market()?.quotas(region)).await
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        self.look(self.its_market()?.reservations(region)).await
    }

    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        let work = self.its_market()?.price_history(region, server_type, since);
        self.look(work).await
    }

    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        self.look(self.its_market()?.notice(id)).await
    }

    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        self.look(self.its_market()?.beside(region)).await
    }
}

#[async_trait]
impl Billing for Thrifty {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        self.look(self.its_billing()?.balances()).await
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        self.look(self.its_billing()?.bill(from, until)).await
    }

    fn zone(&self) -> &'static str {
        self.inner.billing().map_or("UTC", Billing::zone)
    }

    fn price_of_asking(&self) -> Usd {
        self.inner
            .billing()
            .map_or(Usd::ZERO, Billing::price_of_asking)
    }
}
