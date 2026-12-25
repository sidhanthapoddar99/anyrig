//! How the person's own servers read in a terminal.

use std::fmt::Write;

use anyrig_inventory::{standing::OwnState, view::OwnServerView};
use anyrig_types::words::{bytes, clean, cost, price, span};
use jiff::SignedDuration;

use super::{Forgotten, Owned};
use crate::{
    output::{Answer, problems},
    table::table,
};

impl Answer for Forgotten {
    fn text(&self) -> String {
        format!(
            "{} is not in anyrig any more. Nothing on it was changed. Its past commands stay in anyrig history.\n",
            clean(&self.name)
        )
    }
}

impl Answer for Owned {
    fn text(&self) -> String {
        if self.servers.is_empty() {
            return format!(
                "No server of your own is in anyrig. Add one: anyrig server add <name> <user@host>\n{}",
                problems(&self.problems)
            );
        }
        let columns = [
            ("Name", false),
            ("State", false),
            ("Address", false),
            ("System", false),
            ("Has", false),
            ("Free disk", true),
            ("Load", true),
            ("Checked", true),
            ("Runs", true),
            ("Price", true),
            ("Cost", true),
        ];
        let rows: Vec<_> = self.servers.iter().map(|one| self.row(one)).collect();
        let mut text = table(columns, &rows);
        for one in &self.servers {
            // A problem below may name the same command already.
            let is_told = |next: &String| {
                let mut problems = self.problems.iter();
                problems.any(|problem| problem.refusal.fix.contains(next))
            };
            if let Some(next) = one.next.as_ref().filter(|next| !is_told(next)) {
                let _ = writeln!(text, "\n{}: {next}", clean(&one.name));
            }
            for more in notes(one) {
                let _ = writeln!(text, "\n{}: {more}", clean(&one.name));
            }
        }
        text + &problems(&self.problems)
    }
}

const NOT_KNOWN: &str = "not known";

impl Owned {
    fn row(&self, one: &OwnServerView) -> [String; 11] {
        let known = |text: Option<String>| text.unwrap_or_else(|| NOT_KNOWN.to_owned());
        let mib = |mib: u64| bytes(mib.saturating_mul(1024 * 1024));
        [
            one.name.clone(),
            one.state.text(),
            known(one.ssh.clone()),
            known(one.system.clone()),
            known(one.has.clone()),
            known(one.free_disk_mib.map(mib)),
            known(
                one.load_percent
                    .map(|load| format!("{}.{:02}", load / 100, load % 100)),
            ),
            one.checked_at.map_or_else(
                || "never".to_owned(),
                |at| format!("{} ago", span(self.read_at.duration_since(at))),
            ),
            one.open_runs.to_string(),
            one.price_per_hour.map_or_else(|| "free".to_owned(), price),
            known(one.cost.map(cost)),
        ]
    }
}

/// What a person should know before they send work there.
fn notes(one: &OwnServerView) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(missing) = one
        .tools_missing
        .as_ref()
        .filter(|missing| !missing.is_empty())
    {
        notes.push(format!("it has no {}", missing.join(" and no ")));
    }
    let off = one.clock_off_seconds.unwrap_or_default();
    if off.abs() > 60 {
        let far = span(SignedDuration::from_secs(off.abs()));
        let way = if off > 0 { "ahead of" } else { "behind" };
        notes.push(format!("its clock is {far} {way} this computer's"));
    }
    if one.state == OwnState::NotConfirmed {
        notes.push("nothing is sent to it before you confirm its host key".to_owned());
    }
    notes
}
