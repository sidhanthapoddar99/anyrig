//! `anyrig fleets`: many servers of one kind that work as one.

mod start;
mod text;

use std::time::Duration;

use anyrig_actions::{Engine, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_fleets::fleet::{self, FleetState, FleetView, MemberState, PlanView, WorkKind, shown};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{clean, cost},
};
use clap::Subcommand;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    lasting::{Settles, agrees, first_servers, pause, stops_twice, until_gone},
    output::{Answer, Output},
    renting::Then,
    signals,
    table::facts,
};

use start::Start;
pub(super) use text::{known, left, wrong};

/// Between two looks of a command that waits, at most. Each one asks the servers.
const PAUSE: Duration = Duration::from_secs(10);
/// And right after something changed, because then the next task can often begin.
const SOON: Duration = Duration::from_millis(500);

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

impl Fleets {
    /// Whether it ends with a code that says how the work went.
    pub(crate) fn waits(&self) -> bool {
        matches!(self.command, Some(FleetsCommand::Wait { .. }))
    }
}

/// Gives the exit code. Only the result of the work is another one than 0.
pub(crate) fn run(fleets: &Fleets, output: Output) -> Result<u8, Refusal> {
    match &fleets.command {
        None => list(fleets.all, output).map(|()| 0),
        Some(FleetsCommand::Start(start)) => begin(start, output).map(|()| 0),
        Some(FleetsCommand::Show { fleet }) => {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            super::carry_on(&engine);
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
    super::carry_on(&engine);
    output.answer(&fleet::listed(&engine, !all)?)
}

fn begin(start: &Start, output: Output) -> Result<(), Refusal> {
    let size = start.size()?;
    let tasks = start.tasks()?;
    let then = || Then::of(start.dry_run, start.yes, output);
    let (renting, then) = start.kind.opens(None, Some(size), output, then)?;
    if let (Then::Start(consent), Some(folder)) = (then, &start.push) {
        renting.may_take(folder, consent)?;
    }
    let engine = &renting.engine;
    anyrig_actions::run(async {
        let looked = first_servers(&renting, &start.kind, then != Then::Show, output).await?;
        let plan = fleet::plan(engine, &start.wanted(looked, size, tasks)?)?;
        let view = PlanView::of(&plan);
        let text = plan.first.text() + "\n" + &facts(&view.lines(engine));
        let Then::Start(consent) = then else {
            output.answer(&Planned(view, text))?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        agrees(engine, consent, output, (&text, "Start the fleet?"))?;
        if !output.json {
            output.note("starting. This can take a few minutes. Ctrl+C ends what was started");
        }
        let asked = stops_twice(output, cut_off())?;
        let begun = fleet::start(engine, &plan, &asked).await;
        super::carry_on(engine);
        let begun = begun?;
        let shown = shown(engine, begun.id.as_str())?;
        if matches!(begun.state, FleetState::Ending | FleetState::Gone) && !is_done(&shown.fleet) {
            let why = shown.fleet.why.as_deref().unwrap_or("it was ended");
            return Err(did_not_start(&shown.fleet, why, asked.times() > 0));
        }
        output.answer(&shown)?;
        if !output.json && shown.fleet.work != WorkKind::None {
            output.note(&format!(
                "the background service hands out the next tasks. Wait for all of them: anyrig fleets wait {}",
                clean(&shown.fleet.name)
            ));
        }
        Ok(())
    })
}

/// Whether it had work, and all of it is done.
fn is_done(fleet: &FleetView) -> bool {
    is_over(fleet) && fleet.tasks.is_good()
}

fn cut_off() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was cut off, so some of its servers may still run and cost money",
        "The next look ends what was left halfway. See them: anyrig fleets",
    )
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

fn wait(word: &str, output: Output) -> Result<u8, Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let id = fleet::one(&engine, word)?.id;
    super::carry_on(&engine);
    anyrig_actions::run(async {
        // A server that is just being started for a lost one ends in order first, or it would be left halfway.
        let asked = stops_twice(output, cut_off())?;
        let mut settles = Settles::default();
        let mut said = String::new();
        let (mut time, mut stood) = (SOON, None);
        loop {
            // The config is read again each time, because a cap may have changed meanwhile.
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            settles.when_due(&engine, output).await;
            fleet::look(&engine, &id, &asked).await?;
            let now = shown(&engine, id.as_str())?;
            if now.fleet.state == FleetState::Gone || is_over(&now.fleet) {
                let is_good = now.fleet.tasks.is_good();
                output.answer(&now)?;
                return Ok(u8::from(!is_good));
            }
            if asked.times() > 0 {
                return Err(waits_no_more(&id));
            }
            let stands = (now.fleet.running, now.fleet.tasks);
            time = if stood == Some(stands) {
                (time * 2).min(PAUSE)
            } else {
                SOON
            };
            stood = Some(stands);
            let line = progress(&now.fleet);
            if line != said && !output.json {
                output.note(&line);
                said = line;
            }
            pause(time, &asked).await;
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
    if before.fleet.state == FleetState::Gone {
        output.answer(&before)?;
        if !output.json {
            output.note("it was gone already, so nothing was ended");
        }
        return Ok(());
    }
    if !output.json || consent.is_none() {
        output.answer(&before)?;
    }
    let Some(consent) = consent else {
        if !output.json {
            output.note("this was a dry run, so nothing was ended");
        }
        return Ok(());
    };
    consent.ask("End all of them?", "nothing was ended")?;
    if !output.json {
        output.note("ending. This returns once the provider says that all are gone");
    }
    anyrig_actions::run(async {
        let id = before.fleet.id.clone();
        let open = before.fleet.members.iter().filter(|one| {
            let is_gone = matches!(one.state, MemberState::Ended | MemberState::Lost);
            !is_gone
        });
        let ids: Vec<_> = open.map(|one| one.id.clone()).collect();
        signals::watch(output, move || Some(anyrig_actions::end::cut_off(&ids)))?;
        fleet::ask_to_end(&engine, id.as_str())?;
        let what = format!("Fleet {}", before.fleet.name);
        // Another program may be in the middle of a look at it, and then it does the ending itself.
        until_gone(&what, &format!("anyrig fleets end {id}"), || async {
            let looked = fleet::look(&engine, &id, &Asked::default()).await?;
            let now = fleet::one(&engine, id.as_str())?;
            let left = now.why.clone().unwrap_or_default();
            Ok((
                looked.is_some(),
                (now.state != FleetState::Gone).then_some(left),
            ))
        })
        .await?;
        output.answer(&shown(&engine, id.as_str())?)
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
