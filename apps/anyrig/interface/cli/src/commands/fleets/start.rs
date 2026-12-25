//! What `anyrig fleets start` takes, and what that asks for.

use std::path::{Path, PathBuf};

use anyrig_actions::{given, start};
use anyrig_fleets::{
    Looked,
    fleet::{self, Work, WorkKind},
};
use anyrig_lifecycle::Size;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};

use crate::renting::Kind;

/// The name stands first and without a dash, and nothing starts without a limit, because servers may start while nobody
/// looks.
#[derive(Debug, clap::Args)]
#[command(
    mut_arg("name", |it| it.long(None).index(1).required(true).value_name("FLEET")
        .help("What to call it. Two open fleets never share a name")),
    mut_arg("max_usd", |it| it.required(true)
        .help("The most that the fleet may ever cost, with the servers that replace lost ones"))
)]
pub(super) struct Start {
    #[command(flatten)]
    pub(super) kind: Kind,
    /// How many servers, 1 to 50
    #[arg(long, value_name = "NUMBER", value_parser = given::number)]
    count: u32,
    /// End all of them again when fewer than this come up. The default is all of them
    #[arg(long, value_name = "NUMBER", value_parser = given::number)]
    at_least: Option<u32>,
    /// How many lost servers may be replaced without asking you, under the same limit
    #[arg(long, value_name = "NUMBER", default_value_t = 0)]
    replace: u32,
    /// The most that an hour of a server for a lost one may cost. The default is the price of the first ones
    #[arg(long, value_name = "DOLLARS", value_parser = given::dollars, requires = "replace")]
    most_per_hour: Option<Usd>,
    /// Run the command once on every server
    #[arg(long, conflicts_with = "tasks")]
    each: bool,
    /// Run the command once for each line of this file. The line is its last word
    #[arg(long, value_name = "FILE")]
    tasks: Option<PathBuf>,
    /// A folder here that goes to every server before its first task. No .env file goes. The tasks run in it
    #[arg(long, value_name = "LOCAL")]
    pub(super) push: Option<PathBuf>,
    /// A path on the server that comes back after each task that is done
    #[arg(long, value_name = "REMOTE", requires = "into", value_parser = given::word)]
    pull: Option<String>,
    /// The folder here that takes it, with a folder of its own for each task
    #[arg(long, value_name = "LOCAL", requires = "pull")]
    into: Option<PathBuf>,
    /// How often a command that failed runs again
    #[arg(long, value_name = "NUMBER", default_value_t = 0)]
    retries: u32,
    /// Run a task again when its server was lost in the middle of it. Some of it may have been done already, so do not
    /// use it for a command that sends or pays something
    #[arg(long)]
    repeat_lost: bool,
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
    #[arg(last = true, index = 2, value_name = "COMMAND")]
    command: Vec<String>,
}

impl Start {
    pub(super) fn size(&self) -> Result<Size, Refusal> {
        let size = start::size(Some(self.count), self.at_least).map_err(|wrong| wrong.refusal)?;
        size.ok_or_else(|| Refusal::internal("A fleet has no number"))
    }

    /// The same for the list of tasks, which is read before anybody is asked.
    pub(super) fn tasks(&self) -> Result<Vec<String>, Refusal> {
        let tasks = self.tasks.as_deref().map(lines).transpose()?;
        Ok(tasks.unwrap_or_default())
    }

    pub(super) fn wanted(
        &self,
        looked: Looked,
        size: Size,
        tasks: Vec<String>,
    ) -> Result<fleet::Wanted, Refusal> {
        let text = |path: &PathBuf| {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            path.to_string_lossy().into_owned()
        };
        let kind = match (self.each, &self.tasks) {
            (true, _) => WorkKind::Each,
            (false, Some(_)) => WorkKind::Tasks,
            (false, None) => WorkKind::None,
        };
        let (name, limit) = self.kind.name_and_limit();
        let missing = || Refusal::internal("A fleet has no name or no limit");
        Ok(fleet::Wanted {
            name: name.ok_or_else(missing)?.to_owned(),
            looked,
            most_per_hour: self.most_per_hour,
            size,
            max_usd: limit.ok_or_else(missing)?,
            replaces: self.replace,
            work: Work {
                kind,
                // Whole paths, because another program may go on with it from another folder.
                push: self.push.as_ref().map(text),
                pull: self.pull.clone().zip(self.into.as_ref().map(text)),
                retries: self.retries,
                repeats_lost: self.repeat_lost,
                keeps: self.keep,
            },
            command: self.command.clone(),
            tasks,
        })
    }
}

/// One task for each line that is not empty.
fn lines(file: &Path) -> Result<Vec<String>, Refusal> {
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
