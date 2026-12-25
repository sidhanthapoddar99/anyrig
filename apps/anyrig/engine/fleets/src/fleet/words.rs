//! A fleet in words: what it would be before somebody agrees, and what came of it.

use anyrig_actions::{CapLeft, Engine};
use anyrig_types::{
    money::Usd,
    server::Capacity,
    words::{cost, count, price},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::fleet::{Plan, WorkKind, view::FleetView};

/// What a fleet would be, for a person who has to agree to it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct PlanView {
    /// Always true. Nothing was started.
    pub planned: bool,
    pub name: String,
    pub account: String,
    pub provider: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub wanted: u32,
    pub at_least: u32,
    /// How many the caps have room for now.
    pub fits: u32,
    pub replaces: u32,
    pub work: WorkKind,
    pub tasks: u32,
    /// Of one server.
    pub price_per_hour: Usd,
    /// The most that the first servers can cost until their end.
    pub most_at_the_start: Usd,
    /// The most that the fleet may ever cost, with the servers that replace lost ones.
    pub max_usd: Usd,
    /// The end of all of them.
    #[schemars(with = "String")]
    pub end: Timestamp,
    /// What is left of each cap once one server has its money.
    pub caps: Vec<CapLeft>,
}

impl PlanView {
    pub fn of(plan: &Plan) -> Self {
        let fleet = &plan.fleet;
        Self {
            planned: true,
            name: fleet.name.clone(),
            account: fleet.account.clone(),
            provider: fleet.provider.clone(),
            region: fleet.region.clone(),
            server_type: fleet.server_type.clone(),
            capacity: fleet.capacity,
            wanted: fleet.wanted,
            at_least: fleet.at_least,
            fits: plan.fits,
            replaces: fleet.replaces,
            work: fleet.work.kind,
            tasks: u32::try_from(plan.tasks.len()).unwrap_or(u32::MAX),
            price_per_hour: fleet.price_per_hour,
            most_at_the_start: plan.most,
            max_usd: fleet.max_usd,
            end: fleet.end,
            caps: plan.rooms.iter().cloned().map(CapLeft::from).collect(),
        }
    }

    /// Each fact behind its name.
    pub fn lines(&self, engine: &Engine) -> Vec<(&'static str, String)> {
        let how = match self.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "spot, so the provider may take it back at any time",
        };
        let mut lines = vec![
            ("Fleet", self.name.clone()),
            (
                "Servers",
                format!("{} of {}, {how}", self.wanted, self.server_type),
            ),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
            ("Work", work(self.work, self.tasks)),
            (
                "Price",
                format!("{} for each server", price(self.price_per_hour)),
            ),
            ("Ends by itself", engine.times().whole(self.end)),
            ("Most at the start", cost(self.most_at_the_start)),
            ("Most it may ever cost", cost(self.max_usd)),
        ];
        if self.at_least < self.wanted {
            let less = format!("All end when fewer than {} come up", self.at_least);
            lines.push(("At least", less));
        }
        if self.fits < self.wanted {
            lines.push((
                "Room now",
                format!("The caps have room for {} of them", self.fits),
            ));
        }
        if self.replaces > 0 {
            let what = format!(
                "Up to {} are replaced without a question, under the same limit",
                count(self.replaces as usize, "lost server")
            );
            lines.push(("Replaces", what));
        }
        lines
    }
}

fn work(kind: WorkKind, tasks: u32) -> String {
    match kind {
        WorkKind::None => "none. You work on the servers with anyrig exec".to_owned(),
        WorkKind::Each => "the same command once on every server".to_owned(),
        WorkKind::Tasks => format!("{}, each on one server", count(tasks as usize, "task")),
    }
}

impl FleetView {
    /// Such as "3 left of 100, 2 failed".
    pub fn work_left(&self) -> String {
        if self.work == WorkKind::None {
            return "no tasks".to_owned();
        }
        let mut text = format!("{} left of {}", self.tasks.left, self.tasks.all);
        for (number, what) in [
            (self.tasks.failed, "failed"),
            (self.tasks.given_up, "given up"),
        ] {
            if number > 0 {
                text.push_str(&format!(", {number} {what}"));
            }
        }
        text
    }
}
