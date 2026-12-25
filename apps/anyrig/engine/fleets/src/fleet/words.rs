//! A fleet in words: what it would be before somebody agrees, and what came of it.

use anyrig_actions::{Engine, start::Rental};
use anyrig_types::{
    money::Usd,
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
    /// The first servers, as a start of the same number shows them.
    pub servers: Rental,
    pub wanted: u32,
    pub at_least: u32,
    pub replaces: u32,
    pub work: WorkKind,
    pub tasks: u32,
    /// Whether a task whose server was lost runs again, although some of it may have been done.
    pub repeats_lost: bool,
    /// The most that an hour of any of its servers may ever cost.
    pub most_per_hour: Option<Usd>,
    /// The most that the first servers can cost until their end.
    pub most_at_the_start: Usd,
    /// The most that the fleet may ever cost, with the servers that replace lost ones.
    pub max_usd: Usd,
    /// The end of all of them.
    #[schemars(with = "String")]
    pub end: Timestamp,
}

impl PlanView {
    pub fn of(plan: &Plan) -> Self {
        let fleet = &plan.fleet;
        Self {
            planned: true,
            name: fleet.name.clone(),
            servers: plan.first.clone(),
            wanted: fleet.wanted,
            at_least: fleet.at_least,
            replaces: fleet.replaces,
            work: fleet.work.kind,
            tasks: u32::try_from(plan.tasks.len()).unwrap_or(u32::MAX),
            repeats_lost: fleet.work.repeats_lost,
            most_per_hour: fleet.agreed.frame.most_per_hour,
            most_at_the_start: fleet.most_first,
            max_usd: fleet.max_usd,
            end: fleet.end,
        }
    }

    /// What a person agrees to beside the first servers, each fact behind its name.
    pub fn lines(&self, engine: &Engine) -> Vec<(&'static str, String)> {
        let mut lines = vec![
            ("Fleet", self.name.clone()),
            ("Work", work(self.work, self.tasks)),
            ("Ends by itself", engine.times().whole(self.end)),
            ("Most at the start", cost(self.most_at_the_start)),
            ("Most it may ever cost", cost(self.max_usd)),
        ];
        if self.at_least < self.wanted {
            let less = format!("All end when fewer than {} come up", self.at_least);
            lines.push(("At least", less));
        }
        if self.replaces > 0 {
            let most = self.most_per_hour.map(price);
            let most = most.map_or_else(String::new, |most| format!(", for at most {most} each"));
            let what = format!(
                "Up to {} are replaced without a question, by the same choice under the same limit{most}",
                count(self.replaces as usize, "lost server")
            );
            lines.push(("Replaces", what));
        }
        if self.work != WorkKind::None {
            let what = if self.repeats_lost {
                "runs again on another server, although some of it may have been done already"
            } else {
                "is named as lost and does not run again, because some of it may have been done already"
            };
            lines.push(("A task whose server is lost", what.to_owned()));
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
        let its = &self.tasks;
        let mut text = format!("{} left of {}", its.left, its.all);
        for (number, what) in [
            (its.failed, "failed"),
            (its.lost, "lost"),
            (its.given_up, "given up"),
            (its.not_here, "with results that are not here"),
        ] {
            if number > 0 {
                text.push_str(&format!(", {number} {what}"));
            }
        }
        text
    }
}
