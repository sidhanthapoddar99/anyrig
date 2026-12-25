//! What `anyrig fleets start` takes, and what that asks for.

use std::path::PathBuf;

use anyrig_actions::{given, need::Need, start};
use anyrig_fleets::fleet::{self, Work, WorkKind};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use clap::ValueEnum;
use jiff::SignedDuration;

use crate::commands::up::How;

#[derive(Debug, clap::Args)]
pub(super) struct Start {
    /// What to call it. Two open fleets never share a name
    #[arg(value_parser = given::name)]
    name: String,
    /// How many servers, 1 to 50
    #[arg(long, value_name = "N")]
    count: u32,
    /// End all of them again when fewer than this come up. The default is all of them
    #[arg(long, value_name = "N")]
    at_least: Option<u32>,
    /// The most that the fleet may ever cost, with the servers that replace lost ones
    #[arg(long, value_name = "DOLLARS", value_parser = given::dollars)]
    max_usd: Usd,
    /// How many lost servers may be replaced without asking you, under the same limit
    #[arg(long, value_name = "N", default_value_t = 0)]
    replace: u32,
    /// The provider's own word for the size of each server
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// What each server needs instead of a type: cpus=32,mem=64G
    #[arg(long, conflicts_with = "server_type")]
    need: Option<Need>,
    /// The account in config.toml that pays
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// Where they run
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// How they are paid for
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    capacity: How,
    /// When all of them end by themselves, counted from now: 2h, or 90m
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: Option<SignedDuration>,
    /// What it is for, in your own words
    #[arg(long, value_name = "TEXT", value_parser = given::word)]
    description: Option<String>,
    /// The project it belongs to
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    project: Option<String>,
    /// A label for each server. Give the option again for another one
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// Run the command once on every server
    #[arg(long, conflicts_with = "tasks")]
    each: bool,
    /// Run the command once for each line of this file. The line is its last word
    #[arg(long, value_name = "FILE")]
    tasks: Option<PathBuf>,
    /// A folder here that goes to every server before its first task. The tasks run in it
    #[arg(long, value_name = "LOCAL")]
    push: Option<PathBuf>,
    /// A path on the server that comes back after each task that is done
    #[arg(long, value_name = "REMOTE", requires = "into", value_parser = given::word)]
    pull: Option<String>,
    /// The folder here that takes it, with a folder of its own for each task
    #[arg(long, value_name = "LOCAL", requires = "pull")]
    into: Option<PathBuf>,
    /// How often a command that failed runs again
    #[arg(long, value_name = "N", default_value_t = 0)]
    retries: u32,
    /// How the tasks are shared: each free server gets the next one, or every server gets its share at the
    /// start and goes on without this computer
    #[arg(long, value_enum, default_value = "next")]
    spread: Spread,
    /// Keep the servers that have no work until the fleet ends
    #[arg(long)]
    keep: bool,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    pub(super) dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    pub(super) yes: bool,
    /// The command for the work, behind two dashes. No shell reads it
    #[arg(last = true, value_name = "COMMAND")]
    command: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Spread {
    Next,
    Even,
}

impl Start {
    pub(super) fn wanted(&self) -> Result<fleet::Wanted, Refusal> {
        let text = |path: &PathBuf| {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            path.to_string_lossy().into_owned()
        };
        let kind = match (self.each, &self.tasks) {
            (true, _) => WorkKind::Each,
            (false, Some(_)) => WorkKind::Tasks,
            (false, None) => WorkKind::None,
        };
        let tasks = self.tasks.as_ref().map(lines).transpose()?;
        Ok(fleet::Wanted {
            server: start::Wanted {
                account: self.account.clone(),
                server_type: self.server_type.clone(),
                region: self.region.clone(),
                capacity: self.capacity.capacity(),
                time: self.time,
                max_usd: None,
                key: None,
                name: Some(self.name.clone()),
                description: self.description.clone(),
                project: self.project.clone(),
                labels: self.labels.clone(),
            },
            need: self.need.clone(),
            count: self.count,
            at_least: self.at_least,
            max_usd: self.max_usd,
            replaces: self.replace,
            work: Work {
                kind,
                // Whole paths, because another program may go on with it from another folder.
                push: self.push.as_ref().map(text),
                pull: self.pull.clone().zip(self.into.as_ref().map(text)),
                retries: self.retries,
                is_even: self.spread == Spread::Even,
                keeps: self.keep,
            },
            command: self.command.clone(),
            tasks: tasks.unwrap_or_default(),
        })
    }
}

/// One task for each line that is not empty.
fn lines(file: &PathBuf) -> Result<Vec<String>, Refusal> {
    let text = std::fs::read_to_string(file).map_err(|e| {
        Refusal::new(
            Cause::Usage,
            format!("The tasks in {} cannot be read: {e}", file.display()),
            "Give a text file with one task on each line",
        )
    })?;
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    Ok(lines.map(ToOwned::to_owned).collect())
}
