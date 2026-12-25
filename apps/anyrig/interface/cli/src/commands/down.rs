//! `anyrig down`: ends servers, and comes back once their provider says that they are gone.

use std::{collections::BTreeMap, future::poll_fn, pin::Pin, task::Poll};

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_lifecycle::Ended;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{clean, count, span},
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    engine::{self, Engine},
    find::{self, Labelled, Server},
    given,
    output::{Answer, Output},
    signals,
    table::table,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Down {
    /// The server's name or its ID
    #[arg(
        value_name = "NAME|ID",
        value_parser = given::word,
        required_unless_present = "labels",
        conflicts_with = "labels"
    )]
    server: Option<String>,
    /// End the server with this label. Give the option again for another one, and every one has to match
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// End all of them when more than one server has these labels
    #[arg(long, requires = "labels")]
    many: bool,
    /// Show what it would end, and end nothing
    #[arg(long)]
    dry_run: bool,
    /// End it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

/// The servers that were asked for, all of them gone unless this is a plan.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Downed {
    pub(crate) servers: Vec<One>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct One {
    pub(crate) id: RecordId,
    /// Nothing when its record cannot be read.
    pub(crate) name: Option<String>,
    pub(crate) outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Outcome {
    /// It is open, and this would end it. Nothing was ended.
    Planned,
    /// It was ended now, and the provider says that it is gone.
    Ended,
    /// It was gone before.
    AlreadyGone,
}

pub(crate) fn run(down: &Down, output: Output) -> Result<(), Refusal> {
    let consent = match down.dry_run {
        true => None,
        false => Some(Consent::of(down.yes, output)?),
    };
    let engine = open(down, output)?;
    let (servers, unknown) = down.find(&engine)?;
    let open = servers.iter().filter(|server| server.open).count();
    if !output.json && open > 0 {
        output.print(&listed(&servers, &engine));
    }
    let Some(consent) = consent else {
        if output.json || open == 0 {
            output.answer(&planned(&servers))?;
        }
        if !output.json {
            output.note("this was a dry run, so nothing was ended");
        }
        return unknown_ones(&unknown, "Nothing was ended").map_or(Ok(()), Err);
    };
    if open > 0 {
        let question = if open == 1 { "End it?" } else { "End them?" };
        consent.ask(question, "nothing was ended")?;
        if !output.json {
            output.note("ending. This returns once the provider says that it is gone");
        }
    }
    engine::run(async {
        let ids: Vec<_> = servers.iter().map(|server| server.id.clone()).collect();
        signals::watch(output, move || Some(stopped(&ids)))?;
        let mut ends: Vec<_> = Vec::new();
        for server in &servers {
            let engine = &engine;
            ends.push(async move {
                let provider = engine.provider(&server.provider, &server.profile)?;
                engine.life(&*provider).end(&server.id).await
            });
        }
        // All at once, because each one costs money until it is asked to end.
        let ends = together(ends).await;
        report(servers, ends, &unknown, output)
    })
}

/// An error in config.toml or a database that cannot be read must not keep a server alive. The caps play no
/// part in an end, and an ID needs nothing but its proof.
fn open(down: &Down, output: Output) -> Result<Engine, Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), anyrig_providers::NAMES).unwrap_or_default();
    let store = match Store::open(&home) {
        Ok(store) => store,
        Err(why) => {
            let id = down.server.as_deref().and_then(|word| word.parse().ok());
            if !id.is_some_and(|id: RecordId| home.proof(&id).exists()) {
                return Err(why);
            }
            if !output.json {
                output.note(&format!(
                    "{}. The server is ended by its proof alone",
                    why.message
                ));
            }
            Store::empty(&home)?
        }
    };
    Engine::with(home, config, store)
}

impl Down {
    /// The servers to end, and the open ones of which nobody can tell whether they are meant too.
    fn find(&self, engine: &Engine) -> Result<(Vec<Server>, Vec<String>), Refusal> {
        if let Some(word) = &self.server {
            return Ok((vec![find::one(engine, word)?], Vec::new()));
        }
        let labels: BTreeMap<_, _> = given::labels(&self.labels)?;
        let Labelled {
            open,
            past,
            unknown,
        } = find::labelled(engine, &labels)?;
        if open.len() > 1 && !self.many {
            let which: Vec<_> = open.iter().map(Server::called).collect();
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} open servers have these labels: {}",
                    open.len(),
                    which.join(", ")
                ),
                "Add --many to end all of them, or name one by its ID",
            ));
        }
        Ok((if open.is_empty() { past } else { open }, unknown))
    }
}

fn planned(servers: &[Server]) -> Downed {
    let one = |server: &Server| One {
        id: server.id.clone(),
        name: server.name.clone(),
        outcome: if server.open {
            Outcome::Planned
        } else {
            Outcome::AlreadyGone
        },
    };
    Downed {
        servers: servers.iter().map(one).collect(),
    }
}

/// What would end, for a person to read before the question.
fn listed(servers: &[Server], engine: &Engine) -> String {
    let now = engine.now();
    let row = |server: &Server| {
        let record = server.record.as_ref();
        let its = record.and_then(|record| record.server());
        let end = its.map(|its| match its.proved_end {
            Some(end) => span(end.duration_since(now)),
            None => "not proved".to_owned(),
        });
        let not_known = || "not known".to_owned();
        [
            server.name.clone().unwrap_or_else(not_known),
            its.map_or_else(not_known, |its| its.server_type.clone()),
            server.provider.clone(),
            end.unwrap_or_else(not_known),
            server.id.to_string(),
        ]
    };
    let columns = [
        ("This ends", false),
        ("Type", false),
        ("Provider", false),
        ("Time left", true),
        ("ID", false),
    ];
    let open = servers.iter().filter(|server| server.open);
    table(columns, &open.map(row).collect::<Vec<_>>())
}

/// Everything that came of it. One that failed makes the whole a refusal, which says what is gone all the
/// same.
fn report(
    servers: Vec<Server>,
    ends: Vec<Result<Ended, Refusal>>,
    unknown: &[String],
    output: Output,
) -> Result<(), Refusal> {
    let (mut gone, mut failed) = (Vec::new(), Vec::new());
    for (server, end) in servers.into_iter().zip(ends) {
        match end {
            Ok(ended) => gone.push(One {
                outcome: match ended {
                    Ended::Now => Outcome::Ended,
                    Ended::Before => Outcome::AlreadyGone,
                },
                id: server.id,
                name: server.name,
            }),
            Err(why) => failed.push((server, why)),
        }
    }
    let gone = Downed { servers: gone };
    if failed.is_empty() && unknown.is_empty() {
        return output.answer(&gone);
    }
    if failed.len() == 1 && gone.servers.is_empty() && unknown.is_empty() {
        return Err(failed.remove(0).1);
    }
    let gone = gone.text().replace('\n', ". ");
    let gone = gone.trim_end_matches([' ', '.']).to_owned();
    let Some((_, first)) = failed.first() else {
        return unknown_ones(unknown, &gone).map_or(Ok(()), Err);
    };
    let mut says: Vec<_> = Vec::from_iter((!gone.is_empty()).then_some(gone));
    for (server, why) in &failed {
        let message = why.message.trim_end_matches('.');
        says.push(if why.cause == Cause::KeyLeft {
            message.to_owned()
        } else {
            format!("{} is not confirmed as gone: {message}", server.called())
        });
    }
    let fix = format!("Ask again for each that is left. {}", first.fix);
    Err(Refusal::new(first.cause, says.join(". "), fix))
}

/// The refusal while an open server may have the labels too, and nobody can read whether it does.
fn unknown_ones(unknown: &[String], done: &str) -> Option<Refusal> {
    let first = unknown.first()?;
    let done = if done.is_empty() {
        String::new()
    } else {
        format!("{done}. ")
    };
    Some(Refusal::new(
        Cause::RecordDamaged,
        format!(
            "{done}The labels of {} cannot be read, so nobody can tell whether it is meant too: {}",
            count(unknown.len(), "more open server"),
            unknown.join(", ")
        ),
        format!("End it by its ID: anyrig down {first}"),
    ))
}

fn stopped(ids: &[RecordId]) -> Refusal {
    let all: Vec<_> = ids.iter().map(RecordId::as_str).collect();
    let first = all.first().copied().unwrap_or_default();
    Refusal::new(
        Cause::Stopped,
        format!(
            "It was stopped at once, before the provider said that all are gone, so they may still cost money: {}",
            all.join(", ")
        ),
        format!("Ask again: anyrig down {first}"),
    )
}

/// Runs them side by side, and gives each result in its place.
async fn together<F: Future>(work: Vec<F>) -> Vec<F::Output> {
    let mut work: Vec<_> = work.into_iter().map(Box::pin).map(Doing::Work).collect();
    poll_fn(|cx| {
        let mut is_done = true;
        for one in &mut work {
            if let Doing::Work(future) = one {
                match Pin::as_mut(future).poll(cx) {
                    Poll::Ready(result) => *one = Doing::Done(result),
                    Poll::Pending => is_done = false,
                }
            }
        }
        if is_done {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    let done = work.into_iter().filter_map(|one| match one {
        Doing::Done(result) => Some(result),
        Doing::Work(_) => None,
    });
    done.collect()
}

enum Doing<F: Future> {
    Work(Pin<Box<F>>),
    Done(F::Output),
}

impl Answer for Downed {
    fn text(&self) -> String {
        let line = |one: &One| {
            let name = one.name.as_deref().map(clean);
            let name =
                name.map_or_else(|| one.id.to_string(), |name| format!("{name} ({})", one.id));
            match one.outcome {
                Outcome::Planned => format!("{name} would be ended\n"),
                Outcome::Ended => format!("{name} is gone\n"),
                Outcome::AlreadyGone => format!("{name} was gone already\n"),
            }
        };
        self.servers.iter().map(line).collect()
    }
}
