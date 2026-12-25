use std::fmt::Write;

use anyrig_base::home::Home;
use anyrig_store::Store;
use anyrig_types::cause::{Cause, Refusal};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    commands::update,
    output::{Answer, Output},
};

/// What was removed and what stayed.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Uninstalled {
    pub(crate) program: String,
    /// What is still on the disk: the home, or the files in it that anyrig did not make.
    pub(crate) kept: Vec<String>,
}

impl Answer for Uninstalled {
    fn text(&self) -> String {
        let mut text = format!("Removed {}\n", self.program);
        for path in &self.kept {
            let _ = writeln!(text, "Kept {path}");
        }
        text
    }
}

pub(crate) fn run(purge: bool, output: Output) -> Result<(), Refusal> {
    // Looked for and not made, because a home that was never there needs no uninstall.
    let home = if Home::place()?.exists() {
        Some(Home::open()?)
    } else {
        None
    };
    if let Some(home) = &home {
        nothing_runs(home)?;
        nothing_is_kept(home)?;
    }
    let program = anyrig_update::remove(&update::program()?).map_err(update::refusal)?;
    let kept = match home {
        Some(home) if purge => home.purge()?,
        Some(home) => vec![home.root().to_owned()],
        None => Vec::new(),
    };
    output.answer(&Uninstalled {
        program: program.display().to_string(),
        kept: kept.iter().map(|path| path.display().to_string()).collect(),
    })
}

/// Without anyrig nobody would end a server that still runs, and nobody would see what it costs. A
/// database that cannot be read says nothing about that, so it stops the uninstall too. When the database
/// was lost, the proofs of the servers are what is left.
fn nothing_runs(home: &Home) -> Result<(), Refusal> {
    let proofs = home.proofs()?;
    if !home.database().exists() && proofs.is_empty() {
        return Ok(());
    }
    let store = Store::open(home)?;
    let records = store.list(true)?;
    let mut open: Vec<_> = records
        .sound
        .iter()
        .filter(|record| record.server().is_some())
        .map(|record| record.id.to_string())
        .collect();
    let damaged = records.damaged.into_iter();
    open.extend(damaged.filter(|one| !one.is_kept()).map(|one| one.id));
    for id in proofs {
        if store.get(&id)?.is_none() {
            open.push(id.to_string());
        }
    }
    if open.is_empty() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::ServersRunning,
        format!(
            "These servers may still run and cost money: {}",
            open.join(", ")
        ),
        "End them first",
    ))
}

/// Its proof here is what allows anyrig to delete a bucket, a snapshot or an image, so nothing removes anyrig while
/// one of them still costs money.
fn nothing_is_kept(home: &Home) -> Result<(), Refusal> {
    let proofs = home.kept_proofs()?;
    if !home.database().exists() && proofs.is_empty() {
        return Ok(());
    }
    let store = Store::open(home)?;
    let records = store.list(true)?;
    let mut open: Vec<_> = records
        .sound
        .iter()
        .filter_map(|record| Some((record.kept()?.what.word(), record.id.to_string())))
        .collect();
    let damaged = records.damaged.into_iter().filter(|one| one.is_kept());
    open.extend(damaged.map(|one| ("snapshot", one.id)));
    for id in proofs {
        if store.get(&id)?.is_none() {
            open.push(("snapshot", id.to_string()));
        }
    }
    let Some((word, id)) = open.first() else {
        return Ok(());
    };
    let all: Vec<_> = open.iter().map(|(_, id)| id.as_str()).collect();
    Err(Refusal::new(
        Cause::ThingsKept,
        format!(
            "These are still kept at a provider and cost money: {}",
            all.join(", ")
        ),
        format!("Delete each of them first, such as: anyrig {word} rm {id}"),
    ))
}
