//! What an account may start, where, and what it costs there over time.

use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::Timestamp;

use crate::Failure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    /// Such as `Frankfurt`.
    pub place: Option<String>,
    /// Whether this account can use it right now.
    pub is_on: bool,
}

/// How many the account may have of something at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quota {
    /// The provider's own name of it.
    pub name: String,
    pub region: String,
    /// The types it counts, as the names that [`crate::Offer::server_type`] has. Empty when it counts others.
    pub server_types: Vec<String>,
    /// In the provider's own measure, such as CPUs.
    pub measure: String,
    pub most: u64,
    /// `None` when the provider does not say it.
    pub used: Option<u64>,
    /// How a person asks for more.
    pub more: Option<String>,
}

/// Machines the account has already paid for. anyrig looks at them and never buys one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    /// The provider's own word, such as `savings plan`.
    pub kind: String,
    pub region: Option<String>,
    pub server_type: Option<String>,
    pub count: Option<u32>,
    pub used: Option<u32>,
    pub ends: Option<Timestamp>,
    /// What an hour costs under it. `None` when the provider does not say it.
    pub price_per_hour: Option<Usd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PricePoint {
    pub at: Timestamp,
    pub price_per_hour: Usd,
}

/// Whether the provider is about to take a server away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    None,
    /// It said so, and when, if it said that too.
    Leaving {
        at: Option<Timestamp>,
    },
    /// It took it.
    Taken,
}

/// Each of these may be missing at a provider, and it says so with [`crate::FailureKind::Unsupported`].
#[async_trait]
pub trait Market: Send + Sync {
    async fn regions(&self) -> Result<Vec<Region>, Failure>;

    async fn quotas(&self, region: &str) -> Result<Vec<Quota>, Failure>;

    async fn reservations(&self, region: &str) -> Result<Vec<Reservation>, Failure>;

    /// The Spot or market price of one type, the oldest first.
    async fn price_history(
        &self,
        region: &str,
        server_type: &str,
        since: Timestamp,
    ) -> Result<Vec<PricePoint>, Failure>;

    async fn notice(&self, id: &str) -> Result<Notice, Failure>;
}
