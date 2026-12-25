//! `anyrig models`: a model that answers on a rented GPU, and only here.

mod start;
mod text;

use std::{sync::Arc, time::Duration};

use anyrig_actions::{Engine, given, start as server_start};
use anyrig_base::home::Home;
use anyrig_fleets::{
    Stops, keeper,
    model::{self, Doors, ModelState, ModelView, PlanView, shown},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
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

/// Between two looks at a model that loads.
const LOADING: Duration = Duration::from_secs(5);
/// Between two looks at one that answers.
const OPEN: Duration = Duration::from_secs(30);

#[derive(Debug, clap::Args)]
pub(crate) struct Models {
    #[command(subcommand)]
    command: Option<ModelsCommand>,
    /// Also list the models that are gone
    #[arg(long)]
    all: bool,
}

#[derive(Debug, Subcommand)]
enum ModelsCommand {
    /// Start a model, after its price and a question. It comes back once the model answers
    Start(Box<Start>),
    /// Show one model: its state, its address, its numbers and what it costs
    Show {
        /// The model's name or its ID
        #[arg(value_parser = given::word)]
        model: String,
        /// Print its key and nothing else
        #[arg(long)]
        key: bool,
    },
    /// Hold the way to a model open in this terminal, for when no anyrig serve runs
    Open {
        /// The model's name or its ID
        #[arg(value_parser = given::word)]
        model: String,
    },
    /// End a model and its server. A server that was there before stays
    End {
        /// The model's name or its ID
        #[arg(value_parser = given::word)]
        model: String,
        /// Show what it would end, and end nothing
        #[arg(long)]
        dry_run: bool,
        /// End it without a question
        #[arg(long, conflicts_with = "dry_run")]
        yes: bool,
    },
}

pub(crate) fn run(models: &Models, output: Output) -> Result<(), Refusal> {
    match &models.command {
        None => list(models.all, output),
        Some(ModelsCommand::Start(start)) => begin(start, output),
        Some(ModelsCommand::Show { model, key }) => {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            if *key {
                return the_key(&engine, model, output);
            }
            output.answer(&shown(&engine, model)?)
        }
        Some(ModelsCommand::Open { model }) => open(model, output),
        Some(ModelsCommand::End {
            model,
            dry_run,
            yes,
        }) => end(model, *dry_run, *yes, output),
    }
}

fn list(all: bool, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    output.answer(&model::listed(&engine, !all)?)
}

/// The one place that ever prints a key, for whoever asked for exactly that. An answer for a program names the
/// file and never the key, because such answers are kept in logs.
fn the_key(engine: &Engine, word: &str, output: Output) -> Result<(), Refusal> {
    if output.json {
        return Err(Refusal::new(
            Cause::Usage,
            "A key is never part of a JSON answer",
            "Read it from the file that key_file names: anyrig models show --json",
        ));
    }
    output.print(&format!("{}\n", model::the_key(engine, word)?));
    Ok(())
}

fn begin(start: &Start, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    if start.on.is_none() {
        opted_in(&config, output)?;
    }
    let consent = match start.dry_run {
        true => None,
        false => Some(Consent::of(start.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    anyrig_actions::run(async {
        let plan = model::plan(&engine, &start.wanted()).await?;
        let view = PlanView::of(&plan, &engine);
        let lines = facts(&view.lines(&engine));
        let Some(consent) = consent else {
            output.answer(&Planned(view, lines))?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        for one in engine.settle().await? {
            if !output.json {
                output.note(&one.text());
            }
        }
        if !output.json {
            output.print(&lines);
            consent.ask("Start it?", "nothing was started")?;
            let now = super::config(&engine.home)?.project;
            anyrig_actions::project::is_as_seen(now.as_ref(), engine.config.project.as_ref())?;
            output.note(
                "starting. Loading a model can take many minutes. Ctrl+C ends it with its server until it answers",
            );
        }
        let stops = Arc::new(Stops::default());
        let told = stops.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let begun = model::start(&engine, &plan, &stops).await?;
        if start.no_wait {
            return output.answer(&shown(&engine, begun.id.as_str())?);
        }
        let mut doors = Doors::default();
        let waited = until_it_answers(&engine, begun.id.as_str(), &stops, &mut doors, output).await;
        doors.close_all().await;
        waited?;
        let shown = shown(&engine, begun.id.as_str())?;
        output.answer(&shown)?;
        if !output.json {
            let name = &shown.model.name;
            output.note(&format!(
                "it is reachable while anyrig serve runs, or while this does: anyrig models open {name}"
            ));
            if shown.model.key_file.is_some() {
                output.note(&format!("its key: anyrig models show {name} --key"));
            }
        }
        Ok(())
    })
}

/// The first time, what was started ends. The second time, the program ends where it stands.
fn interrupted(stops: &Stops, output: Output) -> Option<Refusal> {
    if stops.ask() {
        if !output.json {
            output.note(server_start::STOPPING);
        }
        return None;
    }
    let servers = stops.servers();
    Some(if servers.is_empty() {
        Refusal::new(
            Cause::Stopped,
            "It was cut off, and the model and its server may still be there",
            "See it: anyrig models. End it: anyrig models end <name>",
        )
    } else {
        anyrig_actions::end::cut_off(&servers)
    })
}

/// Looks again and again. A model that a person stops before it answers ends with its server, because otherwise
/// nobody would be there who ends one that never answers.
async fn until_it_answers(
    engine: &Engine,
    id: &str,
    stops: &Stops,
    doors: &mut Doors,
    output: Output,
) -> Result<(), Refusal> {
    let mut said = String::new();
    loop {
        if stops.is_asked() {
            model::ask_to_end(engine, id)?;
        }
        let its = model::one(engine, id)?.id;
        // A look that fails once is tried again. Its own time limit ends a model that never answers.
        let looked = model::look(engine, &its, doors).await;
        let now = model::one(engine, id)?;
        match now.state {
            ModelState::Answering => return Ok(()),
            ModelState::Gone => return Err(ended(&now, stops.is_asked())),
            _ => {}
        }
        let line = match (looked, &now.why) {
            (Err(why), _) => why.message,
            (Ok(_), Some(why)) => format!("{}: {why}", now.state.word()),
            (Ok(_), None) => now.state.word().to_owned(),
        };
        if line != said && !output.json {
            output.note(&line);
            said = line;
        }
        let mut pause = LOADING;
        while !pause.is_zero() && !stops.is_asked() {
            let tick = Duration::from_millis(200);
            sleep(tick).await;
            pause = pause.saturating_sub(tick);
        }
        if stops.is_asked() && now.state == ModelState::Ending {
            // The end was tried and did not work yet, so the provider gets a moment.
            sleep(LOADING).await;
        }
    }
}

fn ended(model: &ModelView, is_asked: bool) -> Refusal {
    let why = model
        .why
        .clone()
        .unwrap_or_else(|| "It was told to stop".to_owned());
    let fix = model.output_file.as_ref().map_or_else(
        || "Start it again".to_owned(),
        |file| format!("Read what it printed: {}", file.display()),
    );
    let what = if model.on_existing_server {
        "It was stopped, and its server stays"
    } else {
        "Its server is gone"
    };
    Refusal::new(
        if is_asked {
            Cause::Stopped
        } else {
            Cause::NotHealthy
        },
        format!("Model {} is not served. {what}. {why}", model.name),
        fix,
    )
}

/// Looks at one model for as long as the terminal is open, so everything that anyrig serve does for it happens
/// here too.
fn open(word: &str, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let first = shown(&engine, word)?.model;
    if first.state == ModelState::Gone {
        return Err(ended(&first, false));
    }
    anyrig_actions::run(async {
        let stops = Arc::new(Stops::default());
        let told = stops.clone();
        signals::watch(output, move || {
            (!told.ask()).then(|| {
                Refusal::new(
                    Cause::Stopped,
                    "It was cut off. The model goes on, and its server ends by itself",
                    "See it: anyrig models",
                )
            })
        })?;
        let mut doors = Doors::default();
        let mut said = String::new();
        let mut result = Ok(());
        while !stops.is_asked() {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            let settled = keeper::settle(&engine).await;
            let looked = model::look(&engine, &first.id, &mut doors).await;
            let now = shown(&engine, first.id.as_str())?;
            if now.model.state == ModelState::Gone {
                result = Err(ended(&now.model, false));
                break;
            }
            let wrong = settled.err().or(looked.err()).map(|why| why.message);
            let line = open_line(&now.model, wrong);
            if line != said {
                if output.json {
                    output.answer(&now)?;
                } else {
                    output.note(&line);
                }
                said = line;
            }
            let mut pause = OPEN;
            while !pause.is_zero() && !stops.is_asked() {
                let tick = Duration::from_millis(200);
                sleep(tick).await;
                pause = pause.saturating_sub(tick);
            }
        }
        doors.close_all().await;
        result
    })
}

/// What a person who holds the way open needs to know. It changes only when something does.
fn open_line(model: &ModelView, wrong: Option<String>) -> String {
    let mut line = model.state.word().to_owned();
    if let Some(address) = &model.address {
        line.push_str(&format!(" at {address}"));
    }
    for one in model.why.iter().chain(&wrong).chain(&model.warnings) {
        line.push_str(&format!(". {}", clean(one)));
    }
    line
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
    if before.model.state != ModelState::Gone {
        let question = if before.model.on_existing_server {
            "End the model? Its server stays."
        } else {
            "End the model and its server?"
        };
        consent.ask(question, "nothing was ended")?;
    }
    anyrig_actions::run(async {
        let id = before.model.id.clone();
        let servers: Vec<_> = before.model.server.iter().cloned().collect();
        signals::watch(output, move || Some(anyrig_actions::end::cut_off(&servers)))?;
        model::ask_to_end(&engine, id.as_str())?;
        let mut doors = Doors::default();
        let mut looks = 0;
        loop {
            // Nothing when another program is at a look, and then that one or the next look ends it.
            let looked = model::look(&engine, &id, &mut doors).await?;
            let now = shown(&engine, id.as_str())?;
            if now.model.state == ModelState::Gone {
                return output.answer(&now);
            }
            looks += u32::from(looked.is_some());
            if looks >= 3 {
                let why = now.model.why.unwrap_or_default();
                return Err(Refusal::new(
                    Cause::CannotTell,
                    format!("Model {} is not gone yet. {why}", now.model.name),
                    format!("Ask again: anyrig models end {id}"),
                ));
            }
            sleep(LOADING).await;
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
