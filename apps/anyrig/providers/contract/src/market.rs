//! What an account may start, where, and what it costs there over time.

use anyrig_types::{money::Usd, server::Capacity};
use async_trait::async_trait;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Failure, FailureKind};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub name: String,
    /// Such as `Frankfurt`.
    pub place: Option<String>,
    /// Two letters, as ISO 3166 has them.
    pub country: Option<String>,
    /// Degrees north and east, in thousandths, to find the nearest one.
    pub at: Option<(i32, i32)>,
    /// Whether this account can use it right now. `None` when the provider does not say it.
    pub is_on: Option<bool>,
}

/// How many the account may have of something at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quota {
    /// The provider's own name of it.
    pub name: String,
    pub region: String,
    /// `None` when it counts both.
    pub capacity: Option<Capacity>,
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

/// Whether a server that anyrig starts gets a free place in a reservation. anyrig never names one in a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gets {
    /// The provider gives the next server of this type a free place.
    Surely,
    /// It depends on something that nobody here decides, such as the zone, or on what others start.
    Perhaps,
    /// Such a one goes only to servers that name it, or to another kind of server.
    Never,
}

/// Machines the account has already paid for. anyrig looks at them and never buys one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub id: String,
    /// The provider's own word, such as `savings plan`.
    pub kind: String,
    pub region: Option<String>,
    pub server_type: Option<String>,
    /// 0 when nothing is held, and this only says what it would cost.
    pub count: Option<u32>,
    pub used: Option<u32>,
    pub ends: Option<Timestamp>,
    /// What an hour costs under it. `None` when the provider does not say it.
    pub price_per_hour: Option<Usd>,
    /// It holds machines, which bill also while nobody uses them. Anything else only lowers the price of what runs.
    pub holds_machines: bool,
    pub gets: Gets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PricePoint {
    pub at: Timestamp,
    /// Over all zones of the region.
    pub lowest: Usd,
    pub highest: Usd,
}

/// What a region asks for what is not a server. `None` is not known, and never free.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    pub snapshot_gib_month: Option<Usd>,
    pub image_gib_month: Option<Usd>,
    pub bucket_gib_month: Option<Usd>,
    pub disk_gib_month: Option<Usd>,
    pub address_hour: Option<Usd>,
    /// Steps of the price for a GiB that leaves the provider: from how many GiB in a month, and the price.
    pub traffic_out: Vec<(u64, Usd)>,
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

    async fn beside(&self, _region: &str) -> Result<Beside, Failure> {
        Err(Failure::new(
            FailureKind::Unsupported,
            "The provider says no prices beside those of its servers",
        ))
    }
}
