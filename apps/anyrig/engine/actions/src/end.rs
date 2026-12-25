//! Ending servers: what a person has to type first, all of the ends side by side, and what came of them.

use std::{pin::pin, time::Duration};

use anyrig_base::{home::Home, together::together};
use anyrig_config::Config;
use anyrig_lifecycle::Ended;
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::{clean, count},
};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::time::timeout;

use crate::{
    Engine, Providers, Settled,
    find::{self, Server},
};

/// The servers that were asked for, all of them gone unless this is a plan.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Downed {
    pub servers: Vec<One>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct One {
    pub id: RecordId,
    /// Nothing when its record cannot be read.
    pub name: Option<String>,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// It is open, and this would end it. Nothing was ended.
    Planned,
    /// It was ended now, and the provider says that it is gone.
    Ended,
    /// It was gone before.
    AlreadyGone,
}

/// The servers that somebody picked on a screen, one by one.
#[derive(Clone, Debug)]
pub struct Picked {
    pub servers: Vec<Server>,
    /// What has to be typed before they end.
    pub word: String,
    /// The same as a sentence that asks for it.
    pub asks: String,
}

/// The heads of [`rows`].
pub const HEADS: [&str; 5] = ["This ends", "Type", "Provider", "Time left", "ID"];

impl Picked {
    /// Looks them up by their IDs. Only a server that this computer asked for can be ended on a screen.
    pub fn of(engine: &Engine, ids: &[RecordId]) -> Result<Self, Refusal> {
        let mut servers: Vec<Server> = Vec::new();
        for id in ids {
            if servers.iter().any(|server| server.id == *id) {
                continue;
            }
            let server = find::one(engine, id.as_str())?;
            if let Some(record) = &server.record
                && (record.requester != engine.node || record.owner != engine.node)
            {
                return Err(Refusal::new(
                    Cause::NotOurs,
                    format!("Server {id} was asked for by another computer"),
                    "End it on the computer that asked for it",
                ));
            }
            servers.push(server);
        }
        let (word, asks) = match servers.as_slice() {
            [] => {
                return Err(Refusal::new(
                    Cause::Usage,
                    "No server was picked",
                    "Pick at least one",
                ));
            }
            [server] => word_for(engine, server)?,
            several => {
                let number = several.len().to_string();
                let asks = format!("Type how many servers this ends: {number}");
                (number, asks)
            }
        };
        Ok(Self {
            servers,
            word,
            asks,
        })
    }

    /// Whether what was typed means exactly these servers.
    pub fn is_meant_by(&self, typed: &str) -> bool {
        let typed = typed.trim();
        let is_its_id = || matches!(self.servers.as_slice(), [one] if one.id.as_str() == typed);
        typed == self.word.trim() || is_its_id()
    }

    /// The same as a refusal.
    pub fn check(&self, typed: &str) -> Result<(), Refusal> {
        if self.is_meant_by(typed) {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Usage,
            format!("“{typed}” is not what ends this, so nothing was ended"),
            &self.asks,
        ))
    }
}

/// A server's whole name, and its ID where the name alone could mean another open server.
fn word_for(engine: &Engine, server: &Server) -> Result<(String, String), Refusal> {
    let id = server.id.to_string();
    let Some(name) = &server.name else {
        let asks = format!("Its name cannot be read. Type its ID: {id}");
        return Ok((id, asks));
    };
    let mut same = find::open_with_name(engine, name)?;
    same.retain(|one| *one != server.id);
    let shown = clean(name);
    if same.is_empty() && shown == *name {
        return Ok((name.clone(), format!("Type its whole name: {name}")));
    }
    let asks = if same.is_empty() {
        format!("Its name cannot be typed. Type its ID: {id}")
    } else {
        format!(
            "{} open servers are called {shown}. Type the ID of this one: {id}",
            same.len() + 1
        )
    };
    Ok((id, asks))
}

/// Opens the records for ending these servers. An error in config.toml or a database that cannot be read must
/// not keep a server alive: the caps play no part in an end, and one server with its ID needs nothing but its
/// proof. The text says so when that is all there is.
pub fn open(
    providers: Providers,
    home: Home,
    ids: &[RecordId],
) -> Result<(Engine, Option<String>), Refusal> {
    let config = Config::read(&home.config(), providers.names).unwrap_or_default();
    let (store, note) = match Store::open(&home) {
        Ok(store) => (store, None),
        Err(why) => {
            if !matches!(ids, [id] if home.proof(id).exists()) {
                return Err(why);
            }
            let note = format!("{}. The server is ended by its proof alone", why.message);
            (Store::empty(&home)?, Some(note))
        }
    };
    Ok((Engine::with(providers, home, config, store)?, note))
}

/// What would end, for a person to read first. The heads are [`HEADS`].
pub fn rows(servers: &[Server], engine: &Engine) -> Vec<[String; 5]> {
    let view = engine.view();
    let row = |server: &Server| {
        let record = server.record.as_ref();
        let its = record.and_then(|record| record.server());
        let end = its.map(|its| match its.proved_end {
            Some(end) => view.left(end),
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
    let open = servers.iter().filter(|server| server.open);
    open.map(row).collect()
}

/// How much longer than the ends the look at the other servers may take.
const AFTER_THE_ENDS: Duration = Duration::from_secs(5);

/// Ends them all at once, because each one costs money until it is asked to end. `heard` learns of each
/// result as it comes, with the server's place in the list.
///
/// The other servers are compared with their records meanwhile, and not before: a provider that says nothing about
/// one of them must not hold up an end. What was found out about them comes back too.
pub async fn all(
    engine: &Engine,
    servers: &[Server],
    heard: &dyn Fn(usize, &Result<Ended, Refusal>),
) -> (Vec<Result<Ended, Refusal>>, Vec<Settled>) {
    let ids: Vec<_> = servers.iter().map(|server| server.id.clone()).collect();
    let look = engine.settle(&ids);
    let ends = each(engine, servers, heard);
    let (mut look, mut ends) = (pin!(look), pin!(ends));
    let (mut settled, mut is_looked) = (Ok(Vec::new()), false);
    let ends = loop {
        tokio::select! {
            ends = &mut ends => break ends,
            found = &mut look, if !is_looked => (settled, is_looked) = (found, true),
        }
    };
    if !is_looked && let Ok(found) = timeout(AFTER_THE_ENDS, look).await {
        settled = found;
    }
    // What is left open after this has somebody who goes on with it.
    engine.watch();
    // The person asked for the ends, and those are done, whatever the records of the others look like.
    (ends, settled.unwrap_or_default())
}

async fn each(
    engine: &Engine,
    servers: &[Server],
    heard: &dyn Fn(usize, &Result<Ended, Refusal>),
) -> Vec<Result<Ended, Refusal>> {
    let ends = servers.iter().enumerate().map(|(at, server)| async move {
        let ended = match engine.provider(&server.provider, &server.profile) {
            Ok(provider) => engine.life(&*provider).end(&server.id).await,
            Err(why) => Err(why),
        };
        heard(at, &ended);
        ended
    });
    together(ends.collect()).await
}

impl Downed {
    pub fn planned(servers: &[Server]) -> Self {
        let one = |server: &Server| One {
            id: server.id.clone(),
            name: server.name.clone(),
            outcome: if server.open {
                Outcome::Planned
            } else {
                Outcome::AlreadyGone
            },
        };
        Self {
            servers: servers.iter().map(one).collect(),
        }
    }

    /// Everything that came of it. One that failed makes the whole a refusal, which says what is gone all the
    /// same. `unknown` are open servers of which nobody can tell whether they were meant too.
    pub fn of(
        servers: Vec<Server>,
        ends: Vec<Result<Ended, Refusal>>,
        unknown: &[String],
    ) -> Result<Self, Refusal> {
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
        let gone = Self { servers: gone };
        if failed.is_empty() && unknown.is_empty() {
            return Ok(gone);
        }
        if failed.len() == 1 && gone.servers.is_empty() && unknown.is_empty() {
            return Err(failed.remove(0).1);
        }
        let said = gone.text().replace('\n', ". ");
        let said = said.trim_end_matches([' ', '.']).to_owned();
        let Some((_, first)) = failed.first() else {
            return unknown_ones(unknown, &said).map_or(Ok(gone), Err);
        };
        let mut says: Vec<_> = Vec::from_iter((!said.is_empty()).then_some(said));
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

    /// One line for each server.
    pub fn text(&self) -> String {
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

/// The refusal while an open server may have the labels too, and nobody can read whether it does.
pub fn unknown_ones(unknown: &[String], done: &str) -> Option<Refusal> {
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

/// What is true of ends that are cut off where they stand.
pub fn cut_off(ids: &[RecordId]) -> Refusal {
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
