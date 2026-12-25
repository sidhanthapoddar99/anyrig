//! `anyrig fleets`: many servers of one kind that work as one.

mod start;
mod text;

use std::{sync::Arc, time::Duration};

use anyrig_actions::{Engine, given, start as server_start};
use anyrig_base::home::Home;
use anyrig_fleets::{
    Stops,
    fleet::{self, FleetState, FleetView, PlanView, WorkKind, shown},
    keeper,
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{clean, cost},
};
use clap::Subcommand;
use serde::Serialize;
use tokio::time::sleep;

use crate::{
    ask::Consent,
    commands::{PROVIDERS, up::opted_in},
    output::{Answer, Output},
    signals,
    table::facts,
};

use start::Start;
pub(super) use text::{known, left, wrong};

/// Between two looks of a command that waits. The providers are asked each time.
const PAUSE: Duration = Duration::from_secs(10);

#[derive(Debug, clap::Args)]
pub(crate) struct Fleets {
    #[command(subcommand)]
    command: Option<FleetsCommand>,
    /// Also list the fleets that are gone
    #[arg(long)]
    all: bool,
}

#[derive(Debug, Subcommand)]
enum FleetsCommand {
    /// Start a fleet. It shows the price first, and asks
    Start(Box<Start>),
    /// Show the servers of a fleet, its tasks and what holds it up
    Show {
        /// The fleet's name or its ID
        #[arg(value_parser = given::word)]
        fleet: String,
    },
    /// Wait for the work of a fleet. It ends with 0 when every task is done, and else with 1
    Wait {
        /// The fleet's name or its ID
        #[arg(value_parser = given::word)]
        fleet: String,
    },
    /// End every server of a fleet, and wait until each one is gone
    End {
        /// The fleet's name or its ID
        #[arg(value_parser = given::word)]
        fleet: String,
        /// Show what it would end, and end nothing
        #[arg(long)]
        dry_run: bool,
        /// End it without a question
        #[arg(long, conflicts_with = "dry_run")]
        yes: bool,
    },
}

/// Gives the exit code. Only the result of the work is another one than 0.
pub(crate) fn run(fleets: &Fleets, output: Output) -> Result<u8, Refusal> {
    match &fleets.command {
        None => list(fleets.all, output).map(|()| 0),
        Some(FleetsCommand::Start(start)) => begin(start, output).map(|()| 0),
        Some(FleetsCommand::Show { fleet }) => {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            output.answer(&shown(&engine, fleet)?).map(|()| 0)
        }
        Some(FleetsCommand::Wait { fleet }) => wait(fleet, output),
        Some(FleetsCommand::End {
            fleet,
            dry_run,
            yes,
        }) => end(fleet, *dry_run, *yes, output).map(|()| 0),
    }
}

fn list(all: bool, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    output.answer(&fleet::listed(&engine, !all)?)
}

fn begin(start: &Start, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let wanted = start.wanted()?;
    let consent = match start.dry_run {
        true => None,
        false => Some(Consent::of(start.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    anyrig_actions::run(async {
        let plan = fleet::plan(&engine, &wanted).await?;
        let view = PlanView::of(&plan);
        let Some(consent) = consent else {
            output.answer(&Planned(view, facts(&plan_lines(&plan, &engine))))?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        // A person hears what an earlier anyrig had left halfway, as before every start.
        for one in engine.settle().await? {
            if !output.json {
                output.note(&one.text());
            }
        }
        if !output.json {
            output.print(&facts(&plan_lines(&plan, &engine)));
            consent.ask("Start it?", "nothing was started")?;
            let now = super::config(&engine.home)?.project;
            anyrig_actions::project::is_as_seen(now.as_ref(), engine.config.project.as_ref())?;
            output.note("starting. This can take a few minutes. Ctrl+C ends what was started");
        }
        let stops = Arc::new(Stops::default());
        let told = stops.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let begun = fleet::begin(&engine, &plan)?;
        fleet::look(&engine, &begun.id, &stops).await?;
        let shown = shown(&engine, begun.id.as_str())?;
        if matches!(shown.fleet.state, FleetState::Ending | FleetState::Gone) {
            let why = shown.fleet.why.clone();
            let why = why.unwrap_or_else(|| "its work is over already".to_owned());
            if shown.fleet.tasks.left == 0
                && shown.fleet.tasks.is_good()
                && shown.fleet.tasks.all > 0
            {
                return output.answer(&shown);
            }
            return Err(did_not_start(&shown.fleet, &why, stops.is_asked()));
        }
        output.answer(&shown)?;
        if !output.json && shown.fleet.work != WorkKind::None {
            output.note(&format!(
                "the next tasks are handed out while anyrig looks: anyrig fleets wait {}, or anyrig serve",
                shown.fleet.name
            ));
        }
        Ok(())
    })
}

fn did_not_start(fleet: &FleetView, why: &str, is_asked: bool) -> Refusal {
    let cause = if is_asked {
        Cause::Stopped
    } else if fleet.state == FleetState::Gone {
        Cause::NoCapacity
    } else {
        Cause::CannotTell
    };
    let (left, fix) = if fleet.state == FleetState::Gone {
        (
            "every server of it is gone",
            "Ask for fewer servers, another type or another region".to_owned(),
        )
    } else {
        (
            "some of its servers may still cost money",
            format!("End it: anyrig fleets end {}", fleet.id),
        )
    };
    Refusal::new(
        cause,
        format!(
            "Fleet {} does not run, and {left}. {}",
            fleet.name,
            why.trim_end_matches('.')
        ),
        fix,
    )
}

/// The first time, the starts end what they have started. The second time, the program ends where it stands.
fn interrupted(stops: &Stops, output: Output) -> Option<Refusal> {
    if stops.ask() {
        if !output.json {
            output.note(server_start::STOPPING);
        }
        return None;
    }
    let servers = stops.servers();
    Some(if servers.is_empty() {
        server_start::cut_off(None)
    } else {
        anyrig_actions::end::cut_off(&servers)
    })
}

fn wait(word: &str, output: Output) -> Result<u8, Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let id = fleet::one(&engine, word)?.id;
    anyrig_actions::run(async {
        let stops = Arc::new(Stops::default());
        let told = stops.clone();
        let of = id.clone();
        signals::watch(output, move || {
            // A server that is just being started for a lost one is ended first, or it would be left halfway.
            let is_first = told.ask();
            let servers = told.servers();
            if servers.is_empty() {
                return Some(waits_no_more(&of));
            }
            if is_first && !output.json {
                output.note(server_start::STOPPING);
            }
            (!is_first).then(|| anyrig_actions::end::cut_off(&servers))
        })?;
        let mut said = String::new();
        loop {
            // The config is read again each time, because a cap may have changed meanwhile.
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            if let Err(why) = keeper::settle(&engine).await
                && !output.json
            {
                output.note(&why.message);
            }
            fleet::look(&engine, &id, &stops).await?;
            if stops.is_asked() {
                return Err(waits_no_more(&id));
            }
            let now = shown(&engine, id.as_str())?;
            if now.fleet.state == FleetState::Gone || is_over(&now.fleet) {
                let is_good = now.fleet.tasks.is_good();
                output.answer(&now)?;
                return Ok(u8::from(!is_good));
            }
            let line = progress(&now.fleet);
            if line != said && !output.json {
                output.note(&line);
                said = line;
            }
            sleep(PAUSE).await;
        }
    })
}

/// The fleet goes on, and only the waiting ends.
fn waits_no_more(id: &RecordId) -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It no longer waits. The fleet goes on, and its servers end by themselves",
        format!("Wait again: anyrig fleets wait {id}. End it: anyrig fleets end {id}"),
    )
}

/// Whether every task has its result. The servers may stay, when the fleet keeps them.
fn is_over(fleet: &FleetView) -> bool {
    fleet.tasks.all > 0 && fleet.tasks.left == 0
}

fn progress(fleet: &FleetView) -> String {
    let why = fleet.why.as_ref().map(|why| format!(". {}", clean(why)));
    format!(
        "{} of {} servers run, {}, {} so far{}",
        fleet.running,
        fleet.wanted,
        fleet.work_left(),
        fleet
            .cost_so_far
            .map_or_else(|| "a cost not known".to_owned(), cost),
        why.unwrap_or_default()
    )
}

fn end(word: &str, dry_run: bool, yes: bool, output: Output) -> Result<(), Refusal> {
    let consent = match dry_run {
        true => None,
        false => Some(Consent::of(yes, output)?),
    };
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let before = shown(&engine, word)?;
    if !output.json || consent.is_none() {
        output.answer(&before)?;
    }
    let Some(consent) = consent else {
        if !output.json {
            output.note("this was a dry run, so nothing was ended");
        }
        return Ok(());
    };
    if before.fleet.state != FleetState::Gone {
        consent.ask("End all of them?", "nothing was ended")?;
        if !output.json {
            output.note("ending. This returns once the provider says that all are gone");
        }
    }
    anyrig_actions::run(async {
        let id = before.fleet.id.clone();
        let ids: Vec<_> = before
            .fleet
            .members
            .iter()
            .map(|one| one.id.clone())
            .collect();
        signals::watch(output, move || Some(anyrig_actions::end::cut_off(&ids)))?;
        fleet::ask_to_end(&engine, id.as_str())?;
        // Another program may be in the middle of a look at it, and then it does the ending itself.
        let mut looks = 0;
        loop {
            let looked = fleet::look(&engine, &id, &Stops::default()).await?;
            let now = shown(&engine, id.as_str())?;
            if now.fleet.state == FleetState::Gone {
                return output.answer(&now);
            }
            looks += u32::from(looked.is_some());
            if looks >= 3 {
                let why = now.fleet.why.unwrap_or_default();
                return Err(Refusal::new(
                    Cause::CannotTell,
                    format!("Fleet {} is not gone yet. {why}", now.fleet.name),
                    format!("Ask again: anyrig fleets end {id}"),
                ));
            }
            sleep(PAUSE).await;
        }
    })
}

/// What it would be, with the lines for a person.
#[derive(Serialize)]
#[serde(transparent)]
struct Planned(PlanView, #[serde(skip)] String);

impl Answer for Planned {
    fn text(&self) -> String {
        self.1.clone()
    }
}

fn plan_lines(plan: &fleet::Plan, engine: &Engine) -> Vec<(&'static str, String)> {
    PlanView::of(plan).lines(engine)
}
