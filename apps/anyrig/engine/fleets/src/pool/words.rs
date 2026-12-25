//! What turning a pool on means, for a person who has to agree to it.

use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    server::Capacity,
    words::{cost, price},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::pool::Pool;

/// Everything that a yes stands for. A screen sends it back with the yes, and nothing is turned on when it is
/// not the same any more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlanView {
    /// Always true. Nothing was turned on.
    pub planned: bool,
    pub name: String,
    pub account: String,
    pub provider: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    /// How many wait.
    pub ready: u32,
    /// How long each one may live.
    pub hours: u32,
    pub idle: String,
    pub open: Option<String>,
    /// Of one server.
    pub price_per_hour: Usd,
    /// Of all that wait.
    pub waiting_per_hour: Usd,
    /// The most dollars in 24 hours, for waiting and for working.
    pub day: Usd,
}

impl PlanView {
    pub fn of(pool: &Pool) -> Result<Self, Refusal> {
        let its = &pool.settings;
        let waiting = pool.price_per_hour.micros().checked_mul(its.ready.into());
        let waiting = waiting.ok_or_else(|| Refusal::internal("A price is too large to count"))?;
        Ok(Self {
            planned: true,
            name: pool.name.clone(),
            account: pool.account.clone(),
            provider: pool.provider.clone(),
            region: pool.region.clone(),
            server_type: pool.server_type.clone(),
            capacity: pool.capacity,
            ready: its.ready,
            hours: its.hours,
            idle: its.idle.clone(),
            open: its.open.clone(),
            price_per_hour: pool.price_per_hour,
            waiting_per_hour: Usd::from_micros(waiting),
            day: pool.day,
        })
    }

    /// Refuses a yes to something else than what would be turned on now.
    pub fn is_as_seen(&self, seen: &Self) -> Result<(), Refusal> {
        if self == seen {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Usage,
            "Its price or its settings have changed since you saw them, so it was not turned on",
            "Look at the new numbers and agree again",
        ))
    }

    /// Each fact behind its name.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let how = match self.capacity {
            Capacity::OnDemand => "",
            Capacity::Spot => ", spot, so the provider may take one back at any time",
        };
        let mut lines = vec![
            ("Pool", self.name.clone()),
            (
                "Servers",
                format!("{} of {} wait{how}", self.ready, self.server_type),
            ),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
            ("Waiting costs", price(self.waiting_per_hour)),
            (
                "Most in 24 hours",
                format!("{}, for waiting and for working", cost(self.day)),
            ),
            ("Each one ends", format!("by itself after {}h", self.hours)),
            ("Rests", format!("after {} without a request", self.idle)),
        ];
        lines.extend(self.open.iter().map(|open| ("Only", open.clone())));
        lines
    }
}
