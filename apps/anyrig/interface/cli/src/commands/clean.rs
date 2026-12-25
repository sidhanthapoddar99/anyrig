//! `anyrig clean`: deletes the folders that pushes made on one of the person's own servers.

use anyrig_access::{Folder, KeptFolder as Kept};
use anyrig_actions::{Engine, find, given};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    words::{bytes, clean, span},
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output},
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Clean {
    /// Your own server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// The folders, by name and not by path. All of this computer's folders there when left out
    #[arg(value_name = "FOLDER")]
    names: Vec<String>,
    /// Show what would be deleted, and delete nothing
    #[arg(long)]
    dry_run: bool,
    /// Delete without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

/// What was deleted on an own server, and what stays.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Emptied {
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    pub(crate) is_dry_run: bool,
    pub(crate) folders: Vec<EmptiedFolder>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct EmptiedFolder {
    pub(crate) name: String,
    /// The whole path on the server.
    pub(crate) path: String,
    pub(crate) bytes: Option<u64>,
    /// Whether it is gone now. In a dry run, whether it would go.
    pub(crate) goes: bool,
    /// Why it stays.
    pub(crate) why: Option<String>,
}

pub(crate) fn run(wanted: &Clean, output: Output) -> Result<(), Refusal> {
    let consent = match wanted.dry_run {
        true => None,
        false => Some(Consent::of(wanted.yes, output)?),
    };
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &wanted.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let folders = anyrig_actions::run(host.folders(&wanted.names))?;
    if !output.json && !folders.is_empty() {
        output.print(&listed(&folders, &engine));
    }
    let answer = |folders| Emptied {
        server: record.id.clone(),
        server_name: record.name.clone(),
        is_dry_run: wanted.dry_run,
        folders,
    };
    let view = |folder: &Folder, why: Option<String>| EmptiedFolder {
        name: folder.name.clone(),
        path: folder.path.clone(),
        bytes: folder.kib.map(|kib| kib.saturating_mul(1024)),
        goes: why.is_none(),
        why,
    };
    let stays = |folder: &Folder| folder.stays.map(|why| why.says().to_owned());
    let Some(consent) = consent else {
        let all = folders.iter().map(|folder| view(folder, stays(folder)));
        return output.answer(&answer(all.collect()));
    };
    if folders.iter().any(|folder| folder.stays.is_none()) {
        consent.ask("Delete what goes?", "nothing was deleted")?;
    }
    let mut done = Vec::new();
    for folder in &folders {
        let cleaned = anyrig_actions::run(host.clean(folder))?;
        done.push(view(folder, cleaned.problem.map(|why| why.message)));
    }
    output.answer(&answer(done))
}

fn listed(folders: &[Folder], engine: &Engine) -> String {
    let now = engine.now();
    let row = |folder: &Folder| {
        let mut what = match folder.stays {
            Some(Kept::Gone) => "is not there".to_owned(),
            Some(why) => format!("stays: {}", why.says()),
            None => "goes".to_owned(),
        };
        if folder.stays.is_none() && folder.has_more {
            what += ", with files that no push has put there";
        }
        [
            folder.name.clone(),
            folder.kib.map_or_else(
                || "not known".to_owned(),
                |kib| bytes(kib.saturating_mul(1024)),
            ),
            folder.pushed_at.map_or_else(
                || "not known".to_owned(),
                |at| format!("{} ago", span(now.duration_since(at))),
            ),
            what,
        ]
    };
    let columns = [
        ("Folder", false),
        ("Size", true),
        ("Last push", true),
        ("What happens", false),
    ];
    table(columns, &folders.iter().map(row).collect::<Vec<_>>())
}

impl Answer for Emptied {
    fn text(&self) -> String {
        let name = clean(&self.server_name);
        if self.folders.is_empty() {
            return format!("This computer has no folder on {name}.\n");
        }
        if self.is_dry_run {
            return "This was a dry run, so nothing was deleted.\n".to_owned();
        }
        let line = |one: &EmptiedFolder| match &one.why {
            None => format!("Gone from {name}: {}\n", clean(&one.path)),
            Some(why) => format!("{}\n", clean(why)),
        };
        self.folders.iter().map(line).collect()
    }
}
