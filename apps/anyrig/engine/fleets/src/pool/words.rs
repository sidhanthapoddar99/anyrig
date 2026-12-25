//! What turning a pool on means, for a person who has to agree to it.

use anyrig_actions::{Engine, start::How};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::{cost, count, price},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{agreed::account_of, pool::Plan};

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
    /// What each server needs, when a later one may be of another type.
    pub need: Option<String>,
    pub paid: How,
    /// How many wait.
    pub ready: u32,
    /// How long each one may live.
    pub hours: u32,
    pub idle: String,
    pub open: Option<String>,
    /// The most that an hour of one server may cost.
    pub price_per_hour: Usd,
    /// Of all that wait.
    pub waiting_per_hour: Usd,
    /// The most dollars in 24 hours, for waiting and for working.
    pub day: Usd,
    /// For how many days, and then it turns itself off.
    pub days: u32,
    /// The most that it may ever cost until then.
    pub max_usd: Usd,
}

impl PlanView {
    pub fn of(engine: &Engine, plan: &Plan) -> Result<Self, Refusal> {
        let pool = &plan.pool;
        let its = &pool.settings;
        let times = |one: Usd, times: u32| {
            let all = one.micros().checked_mul(times.into()).map(Usd::from_micros);
            all.ok_or_else(|| Refusal::internal("An amount is too large to count"))
        };
        Ok(Self {
            planned: true,
            name: pool.name.clone(),
            account: account_of(engine, &pool.first.pays),
            provider: pool.first.pays.provider.clone(),
            region: pool.first.region.clone(),
            server_type: pool.first.server_type.clone(),
            need: its.need.clone(),
            paid: pool.first.paid,
            ready: its.ready,
            hours: its.hours,
            idle: its.idle.clone(),
            open: its.open.clone(),
            price_per_hour: pool.price_per_hour,
            waiting_per_hour: times(pool.price_per_hour, its.ready)?,
            day: pool.day,
            days: its.days,
            max_usd: times(pool.day, its.days)?,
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
        let how = match self.paid {
            How::OnDemand => "",
            How::Spot | How::Any => ", spot, so the provider may take one back at any time",
        };
        let servers = match &self.need {
            None => format!("{} of {} wait{how}", self.ready, self.server_type),
            Some(need) => format!(
                "{} of {} wait{how}. A later one may be another type that has {need} for the same price or less",
                self.ready, self.server_type
            ),
        };
        let mut lines = vec![
            ("Pool", self.name.clone()),
            ("Servers", servers),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
            ("Waiting costs", price(self.waiting_per_hour)),
            (
                "Most in 24 hours",
                format!("{}, for waiting and for working", cost(self.day)),
            ),
            (
                "Turns itself off",
                format!(
                    "after {}, so it costs {} at most until then",
                    count(self.days as usize, "day"),
                    cost(self.max_usd)
                ),
            ),
            ("Each one ends", format!("by itself after {}h", self.hours)),
            ("Rests", format!("after {} without a request", self.idle)),
        ];
        lines.extend(self.open.iter().map(|open| ("Only", open.clone())));
        lines
    }
}
