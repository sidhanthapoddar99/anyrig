//! What an account may have and what it paid for. All of it is only looked at.

use std::time::Duration;

use anyrig_base::{
    budget::{self, Purpose},
    random,
};
use anyrig_provider_contract::{
    Balance, Beside, Bill, Billing, Failure, FailureKind, Market, Notice, PricePoint, Quota,
    Region, Reservation,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};
use tokio::time::sleep;

use super::{PAUSE, Polite, again};

impl Polite {
    fn its_market(&self) -> Result<&dyn Market, Failure> {
        let market = self.inner.market();
        market.ok_or_else(|| self.inner.cannot("say what the account may start"))
    }

    fn its_billing(&self) -> Result<&dyn Billing, Failure> {
        let billing = self.inner.billing();
        billing.ok_or_else(|| self.inner.cannot("say what the account paid"))
    }
}

/// One look, in its turn.
macro_rules! look {
    ($self:ident, $its:ident, $method:ident ( $($argument:expr),* )) => {{
        $self.looks_around().await?;
        let its = $self.$its()?;
        again!($self, its, Look, $method($($argument),*))
    }};
}

#[async_trait]
impl Market for Polite {
    async fn regions(&self) -> Result<Vec<Region>, Failure> {
        look!(self, its_market, regions())
    }

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure> {
        look!(self, its_market, quotas(region))
    }

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure> {
        look!(self, its_market, reservations(region))
    }

    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure> {
        look!(self, its_market, price_history(region, server_type, since))
    }

    async fn notice(&self, id: &str) -> Result<Notice, Failure> {
        look!(self, its_market, notice(id))
    }

    async fn beside(&self, region: &str) -> Result<Beside, Failure> {
        look!(self, its_market, beside(region))
    }
}

#[async_trait]
impl Billing for Polite {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        look!(self, its_billing, balances())
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        let its = self.its_billing()?;
        if its.price_of_asking() == Usd::ZERO {
            return look!(self, its_billing, bill(from, until));
        }
        // It goes out once, because each try may cost what a person said yes to once.
        self.looks_around().await?;
        let said = budget::with(Purpose::Look, its.bill(from, until)).await;
        if let Err(failure) = &said
            && failure.kind == FailureKind::RateLimited
        {
            self.manners.slow_down();
        }
        said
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
