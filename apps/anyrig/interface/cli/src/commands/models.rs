//! `anyrig models`: a model that answers on a rented GPU, and only here.

mod start;
mod text;

use std::time::Duration;

use anyrig_actions::{Engine, given};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_fleets::model::{self, Door, ModelState, ModelView, PlanView, shown};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use clap::Subcommand;
use serde::Serialize;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    lasting::{Settles, agrees, first_servers, pause, stops_twice, until_gone},
    output::{Answer, Output},
    renting::{Renting, Then},
    signals,
    table::facts,
};

use start::Start;

/// Between two looks at a model that loads, at most.
const LOADING: Duration = Duration::from_secs(5);
/// And after the first one, because a small model answers at once.
const SOON: Duration = Duration::from_millis(500);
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
    /// Hold the way to a model open in this terminal, for when no background service runs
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
            super::carry_on(&engine);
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
    super::carry_on(&engine);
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
    let then = || Then::of(start.dry_run, start.yes, output);
    if start.on.is_none() {
        let (renting, then) = start.kind.opens(None, None, output, then)?;
        return anyrig_actions::run(goes(start, &renting.engine, Some(&renting), then, output));
    }
    let home = Home::open()?;
    let config = super::config(&home)?;
    let then = then()?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    anyrig_actions::run(goes(start, &engine, None, then, output))
}

/// `renting` is the server to rent. Nothing on one that is there already.
async fn goes(
    start: &Start,
    engine: &Engine,
    renting: Option<&Renting>,
    then: Then,
    output: Output,
) -> Result<(), Refusal> {
    let looked = match renting {
        Some(renting) => {
            Some(first_servers(renting, &start.kind, then != Then::Show, output).await?)
        }
        None => None,
    };
    let plan = model::plan(engine, &start.wanted(looked))?;
    let view = PlanView::of(&plan, engine);
    let mut text = plan.server.as_ref().map(Answer::text).unwrap_or_default();
    text += &facts(&view.lines(engine));
    let Then::Start(consent) = then else {
        output.answer(&Planned(view, text))?;
        if !output.json {
            output.note("this was a dry run, so nothing was started");
        }
        return Ok(());
    };
    agrees(engine, consent, output, (&text, "Start the model?"))?;
    if !output.json {
        output.note(
            "starting. Loading a model can take many minutes. Ctrl+C ends it with its server until it answers",
        );
    }
    let asked = stops_twice(output, cut_off())?;
    let begun = model::start(engine, &plan, &asked).await;
    super::carry_on(engine);
    let begun = begun?;
    let id = begun.id.as_str();
    if !start.no_wait {
        until_it_answers(engine, id, &asked, output).await?;
    }
    let shown = shown(engine, id)?;
    output.answer(&shown)?;
    if !output.json {
        let name = clean(&shown.model.name);
        output.note(&format!(
            "it is reachable while the background service runs, or while this does: anyrig models open {name}"
        ));
        if shown.model.key_file.is_some() {
            output.note(&format!("its key: anyrig models show {name} --key"));
        }
    }
    Ok(())
}

fn cut_off() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was cut off, and the model and its server may still be there",
        "See it: anyrig models. End it: anyrig models end <name>",
    )
}

/// Looks again and again. A model that a person stops before it answers ends with its server, because otherwise
/// nobody would be there who ends one that never answers.
async fn until_it_answers(
    engine: &Engine,
    id: &str,
    asked: &Asked,
    output: Output,
) -> Result<(), Refusal> {
    let mut said = String::new();
    let mut door = Door::default();
    let its = model::one(engine, id)?.id;
    let mut next = SOON;
    loop {
        let is_asked = asked.times() > 0;
        if is_asked {
            model::ask_to_end(engine, id)?;
        }
        // A look that fails once is tried again. Its own time limit ends a model that never answers.
        let looked = model::look(engine, &its, asked, &mut door).await;
        let now = model::one(engine, id)?;
        match now.state {
            ModelState::Answering => return Ok(()),
            ModelState::Gone => return Err(ended(&now, is_asked)),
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
        if is_asked {
            // The end was tried and did not work yet, so the provider gets a moment.
            tokio::time::sleep(LOADING).await;
        } else {
            pause(next, asked).await;
            next = (next * 2).min(LOADING);
        }
    }
}

fn ended(model: &ModelView, is_asked: bool) -> Refusal {
    let why = model
        .why
        .clone()
        .unwrap_or_else(|| "It was told to stop".to_owned());
    let fix = model.job.as_ref().map_or_else(
        || "Start it again".to_owned(),
        |job| format!("Read what it printed: anyrig jobs show {job}"),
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

/// Looks at one model for as long as the terminal is open, so everything that the background service does for it
/// happens here too.
fn open(word: &str, output: Output) -> Result<(), Refusal> {
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let first = shown(&engine, word)?.model;
    if first.state == ModelState::Gone {
        return Err(ended(&first, false));
    }
    anyrig_actions::run(async {
        let asked = std::sync::Arc::new(Asked::default());
        let told = asked.clone();
        signals::watch(output, move || {
            (told.ask() > 1).then(|| {
                Refusal::new(
                    Cause::Stopped,
                    "It was cut off. The model goes on, and its server ends by itself",
                    "See it: anyrig models",
                )
            })
        })?;
        let (mut door, mut settles) = (Door::default(), Settles::default());
        let mut said = String::new();
        while asked.times() == 0 {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            settles.when_due(&engine, output).await;
            let looked = model::look(&engine, &first.id, &asked, &mut door).await;
            let now = shown(&engine, first.id.as_str())?;
            if now.model.state == ModelState::Gone {
                return Err(ended(&now.model, false));
            }
            let line = open_line(&now.model, looked.err().map(|why| why.message));
            if line != said {
                if output.json {
                    output.answer(&now)?;
                } else {
                    output.note(&line);
                }
                said = line;
            }
            let is_well = now.model.state == ModelState::Answering && now.model.is_reachable;
            pause(if is_well { OPEN } else { LOADING }, &asked).await;
        }
        Ok(())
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
        let what = format!("Model {}", before.model.name);
        // Another program may be in the middle of a look at it, and then that one ends it.
        until_gone(&what, &format!("anyrig models end {id}"), || async {
            let looked = model::look(&engine, &id, &Asked::default(), &mut Door::default()).await?;
            let now = model::one(&engine, id.as_str())?;
            let left = now.why.clone().unwrap_or_default();
            Ok((
                looked.is_some(),
                (now.state != ModelState::Gone).then_some(left),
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
