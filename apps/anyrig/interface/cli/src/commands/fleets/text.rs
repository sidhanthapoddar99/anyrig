//! Fleets as text.

use anyrig_fleets::fleet::{
    FleetState, FleetView, Listed, MemberState, MemberView, Shown, TaskState,
};
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    words::{clean, cost, price, span},
};
use jiff::Timestamp;

use crate::{
    output::Answer,
    table::{NONE, facts, table, table_of_used},
};

impl Answer for Listed {
    fn text(&self) -> String {
        let mut text = if self.fleets.is_empty() {
            "No fleet is open. Start one: anyrig fleets start --help\n".to_owned()
        } else {
            let columns = [
                ("Fleet", false),
                ("State", false),
                ("Wanted", true),
                ("Running", true),
                ("Work left", false),
                ("Cost so far", true),
                ("Limit", true),
                ("Ends", true),
                ("ID", false),
            ];
            let rows: Vec<_> = self
                .fleets
                .iter()
                .map(|one| row(one, self.read_at))
                .collect();
            table(columns, &rows)
        };
        for one in &self.fleets {
            if let Some(why) = &one.why {
                text.push_str(&format!("\n{}: {}\n", clean(&one.name), clean(why)));
            }
        }
        text + &wrong(&self.problems)
    }
}

/// What cannot be read, below any other text.
pub(crate) fn wrong(problems: &[Refusal]) -> String {
    let line = |one: &Refusal| {
        format!(
            "\nProblem: {}\nTo fix it: {}\n",
            clean(&one.message),
            clean(&one.fix)
        )
    };
    problems.iter().map(line).collect()
}

/// The time until an end, for a column.
pub(crate) fn left(end: Timestamp, now: Timestamp) -> String {
    if end <= now {
        "none".to_owned()
    } else {
        span(end.duration_since(now))
    }
}

pub(crate) fn known(amount: Option<Usd>) -> String {
    amount.map_or_else(|| "not known".to_owned(), cost)
}

/// Nothing for one that is gone, because its end was sooner than the one it was given.
fn left_of(member: &MemberView, now: Timestamp) -> String {
    if matches!(member.state, MemberState::Ended | MemberState::Lost) {
        return NONE.to_owned();
    }
    let end = member.proved_end;
    end.map_or_else(|| "not proved".to_owned(), |end| left(end, now))
}

fn row(fleet: &FleetView, now: Timestamp) -> [String; 9] {
    [
        fleet.name.clone(),
        fleet.state.word().to_owned(),
        fleet.wanted.to_string(),
        fleet.running.to_string(),
        fleet.work_left(),
        known(fleet.cost_so_far),
        cost(fleet.max_usd),
        if fleet.state == FleetState::Gone {
            NONE.to_owned()
        } else {
            left(fleet.end, now)
        },
        fleet.id.to_string(),
    ]
}

impl Answer for Shown {
    fn text(&self) -> String {
        let fleet = &self.fleet;
        let mut lines = vec![
            ("Fleet", format!("{} ({})", fleet.name, fleet.id)),
            ("State", fleet.state.word().to_owned()),
        ];
        lines.extend(fleet.why.iter().map(|why| ("Why", why.clone())));
        lines.extend([
            (
                "Servers",
                format!(
                    "{} of {} run, {} lost, {} replaced of at most {}",
                    fleet.running, fleet.wanted, fleet.lost, fleet.replaced, fleet.replaces
                ),
            ),
            ("Work", fleet.work_left()),
            (
                "Cost so far",
                format!(
                    "{} of at most {}",
                    known(fleet.cost_so_far),
                    cost(fleet.max_usd)
                ),
            ),
            (
                "Price",
                format!("{} for all that run", price(fleet.price_per_hour)),
            ),
        ]);
        if fleet.state != FleetState::Gone {
            lines.push(("Ends in", left(fleet.end, self.read_at)));
        }
        let holds = fleet.members.iter().filter(|one| one.holds_results);
        let holds: Vec<_> = holds.map(|one| clean(&one.name)).collect();
        if !holds.is_empty() {
            lines.push((
                "Results only there",
                format!(
                    "{}. What a task left on it did not come here, so it stays until the fleet ends. Fetch it \
                     yourself: anyrig pull",
                    holds.join(", ")
                ),
            ));
        }
        let mut text = facts(&lines);
        let columns = [
            ("Server", false),
            ("State", false),
            ("Task", true),
            ("Time left", true),
            ("ID", false),
        ];
        let rows: Vec<_> = fleet
            .members
            .iter()
            .map(|one| {
                [
                    one.name.clone(),
                    one.state.word().to_owned(),
                    one.task
                        .map_or_else(|| "-".to_owned(), |task| task.to_string()),
                    left_of(one, self.read_at),
                    one.id.to_string(),
                ]
            })
            .collect();
        text.push_str(&format!("\n{}", table(columns, &rows)));
        let bad: Vec<_> = fleet
            .task_list
            .iter()
            .filter(|task| {
                let state = task.state;
                matches!(
                    state,
                    TaskState::Failed | TaskState::Lost | TaskState::GivenUp
                ) || task.why.is_some()
            })
            .map(|task| {
                [
                    task.number.to_string(),
                    task.state.word().replace('-', " "),
                    task.code
                        .map_or_else(|| "-".to_owned(), |code| code.to_string()),
                    task.why.clone().unwrap_or_else(|| NONE.to_owned()),
                    task.job
                        .as_ref()
                        .map_or_else(|| NONE.to_owned(), ToString::to_string),
                    task.words.join(" "),
                ]
            })
            .collect();
        if !bad.is_empty() {
            let columns = [
                ("Task", true),
                ("Result", false),
                ("Code", true),
                ("Why", false),
                ("Job", false),
                ("Command", false),
            ];
            text.push_str(&format!("\n{}", table_of_used(columns, &bad)));
        }
        text
    }
}
