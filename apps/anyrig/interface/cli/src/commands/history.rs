//! `anyrig history`: the servers that are gone, and what was run on and copied to every server.

use std::{collections::BTreeMap, path::Path};

use anyrig_inventory::view::{CopyView, Problem, RunView, ServerView, Snapshot};
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    record::{CopyOutcome, Direction},
    server::EndedHow,
    words::{Times, bytes, cost, span},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    filter::Filter,
    output::{Answer, Output, problems},
    since::{Since, since},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct History {
    #[command(flatten)]
    filter: Filter,
    /// Only what still ran then or later: 24h, 7d, or a day such as 2026-12-01
    #[arg(long, value_name = "WHEN", value_parser = since)]
    since: Option<Since>,
}

/// What ran before.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Past {
    #[schemars(with = "String")]
    pub(crate) read_at: Timestamp,
    /// The servers that are gone, newest first.
    pub(crate) servers: Vec<ServerView>,
    /// The commands run on every server that fits, open ones too, newest first.
    pub(crate) runs: Vec<RunView>,
    /// The copies to and from every server that fits, open ones too, newest first.
    pub(crate) copies: Vec<CopyView>,
    /// What needs a person. A past server that cannot be read is one of them, and it is not in `servers`.
    pub(crate) problems: Vec<Problem>,
    #[serde(skip)]
    times: Times,
    /// This computer, to say who asked for a run.
    #[serde(skip)]
    node: NodeId,
}

pub(crate) fn run(history: &History, output: Output) -> Result<(), Refusal> {
    let filter = history.filter.checked()?;
    let inventory = super::inventory()?;
    let times = super::times(inventory.home());
    let Snapshot {
        read_at,
        mut servers,
        mut runs,
        mut copies,
        problems,
        computer,
        ..
    } = inventory.read()?;
    let since = history.since.map(|since| since.at(read_at, &times.zone));
    let since = since.transpose()?;
    // What has not ended yet still runs now.
    let ran_since =
        |ended: Option<Timestamp>| since.is_none_or(|from| ended.unwrap_or(read_at) >= from);
    // A command and a copy belong to their server, so they fit when it does.
    let fits: BTreeMap<RecordId, bool> = servers
        .iter()
        .map(|server| (server.id.clone(), filter.takes(server)))
        .collect();
    let fits = |server: &RecordId| fits.get(server).copied().unwrap_or(filter.is_empty());
    runs.retain(|run| fits(&run.server) && ran_since(run.ended_at));
    copies.retain(|copy| fits(&copy.server) && ran_since(copy.ended_at));
    servers.retain(|server| !server.open && fits(&server.id) && ran_since(server.gone_at));
    output.answer(&Past {
        read_at,
        servers,
        runs,
        copies,
        problems,
        times,
        node: computer.id,
    })
}

/// Why the server is gone. A record of an older anyrig does not say it.
const fn ended_how(server: &ServerView) -> &'static str {
    match server.taking.ended_how {
        Some(how) => how.words(),
        None => EndedHow::NotKnown.words(),
    }
}

impl Past {
    fn when(&self, at: Timestamp) -> String {
        self.times.when(at, self.read_at)
    }

    /// How long it took, or that it is not over.
    fn ran(&self, from: Timestamp, to: Option<Timestamp>) -> String {
        to.map_or_else(
            || "still going".to_owned(),
            |to| span(to.duration_since(from)),
        )
    }

    fn servers(&self) -> String {
        let row = |one: &ServerView| {
            [
                self.when(one.begin()),
                one.name.clone(),
                one.project.clone().unwrap_or_default(),
                one.server_type.clone(),
                one.provider.clone(),
                one.account_or_profile().to_owned(),
                self.ran(one.begin(), one.gone_at),
                ended_how(one).to_owned(),
                one.cost_so_far.map_or_else(|| "not known".to_owned(), cost),
                one.id.to_string(),
            ]
        };
        let columns = [
            ("Started", false),
            ("Server", false),
            ("Project", false),
            ("Type", false),
            ("Provider", false),
            ("Account", false),
            ("Ran for", true),
            ("Ended", false),
            ("Cost", true),
            ("ID", false),
        ];
        table(columns, &self.servers.iter().map(row).collect::<Vec<_>>())
    }

    fn runs(&self) -> String {
        let row = |one: &RunView| {
            let ended = match (one.ended_at, one.exit_code) {
                (_, Some(code)) => code.to_string(),
                (Some(_), None) => "not known".to_owned(),
                (None, None) => String::new(),
            };
            let ran = match one.took(self.read_at) {
                _ if one.may_still_run => "may still run".to_owned(),
                _ if one.ended_at.is_none() => "still going".to_owned(),
                Some(took) => span(took),
                None => "not known".to_owned(),
            };
            [
                self.when(one.started_at),
                one.server_name
                    .clone()
                    .unwrap_or_else(|| one.server.to_string()),
                one.provider.clone(),
                ran,
                ended,
                // What a run on a rented server cost stands with its server.
                match (one.is_own(), one.cost) {
                    (false, _) => String::new(),
                    (true, Some(amount)) => cost(amount),
                    (true, None) => "not known".to_owned(),
                },
                if one.requester == self.node {
                    "this computer".to_owned()
                } else {
                    one.requester.to_string()
                },
                one.command.join(" "),
                // Both files stand in one folder.
                one.stdout
                    .as_deref()
                    .and_then(|file| Path::new(file).parent())
                    .map_or_else(String::new, |folder| folder.display().to_string()),
            ]
        };
        let columns = [
            ("Started", false),
            ("On", false),
            ("Provider", false),
            ("Ran for", true),
            ("Exit code", true),
            ("Own cost", true),
            ("Asked by", false),
            ("Command", false),
            ("Output kept in", false),
        ];
        table(columns, &self.runs.iter().map(row).collect::<Vec<_>>())
    }

    fn copies(&self) -> String {
        let row = |one: &CopyView| {
            let server = one
                .server_name
                .clone()
                .unwrap_or_else(|| one.server.to_string());
            let way = match one.direction {
                Direction::Push => format!("to {server}"),
                Direction::Pull => format!("from {server}"),
            };
            let ended = match (one.outcome, one.ended_at) {
                (Some(CopyOutcome::Whole), _) => "whole",
                (Some(CopyOutcome::BrokenOff), _) => "broke off",
                (Some(CopyOutcome::NotKnown), _) | (None, Some(_)) => "not known",
                (None, None) => "",
            };
            let known = |number: Option<String>| number.unwrap_or_else(|| "not known".to_owned());
            [
                self.when(one.started_at),
                way,
                self.ran(one.started_at, one.ended_at),
                ended.to_owned(),
                known(one.files.map(|files| files.to_string())),
                known(one.bytes.map(bytes)),
                one.from.clone(),
                one.to.clone(),
            ]
        };
        let columns = [
            ("Started", false),
            ("Copied", false),
            ("Took", true),
            ("Ended", false),
            ("Files", true),
            ("Size", true),
            ("From", false),
            ("To", false),
        ];
        table(columns, &self.copies.iter().map(row).collect::<Vec<_>>())
    }
}

impl Answer for Past {
    fn text(&self) -> String {
        let mut parts = Vec::new();
        if !self.servers.is_empty() {
            parts.push(self.servers());
        }
        if !self.runs.is_empty() {
            parts.push(self.runs());
        }
        if !self.copies.is_empty() {
            parts.push(self.copies());
        }
        if parts.is_empty() {
            parts.push("No past server, command or copy to show.\n".to_owned());
        }
        parts.join("\n") + &problems(&self.problems)
    }
}
