//! `anyrig down`: ends servers, and comes back once their provider says that they are gone.

use std::collections::BTreeMap;

use anyrig_actions::{
    Engine,
    end::{self, Downed, unknown_ones},
    find::{self, Labelled, Server},
    given,
};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

use crate::{
    ask::Consent,
    commands::PROVIDERS,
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
            output.answer(&Downed::planned(&servers))?;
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
    anyrig_actions::run(async {
        let ids: Vec<_> = servers.iter().map(|server| server.id.clone()).collect();
        signals::watch(output, move || Some(end::cut_off(&ids)))?;
        let (ends, settled) = end::all(&engine, &servers, &|_, _| {}).await;
        for one in settled.iter().filter(|_| !output.json) {
            output.note(&one.text());
        }
        output.answer(&Downed::of(servers, ends, &unknown)?)
    })
}

fn open(down: &Down, output: Output) -> Result<Engine, Refusal> {
    let id: Option<RecordId> = down.server.as_deref().and_then(|word| word.parse().ok());
    let (engine, note) = end::open(PROVIDERS, Home::open()?, id.as_slice())?;
    if let Some(note) = note.filter(|_| !output.json) {
        output.note(&note);
    }
    Ok(engine)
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

/// What would end, for a person to read before the question.
fn listed(servers: &[Server], engine: &Engine) -> String {
    let [name, kind, provider, left, id] = end::HEADS;
    let columns = [
        (name, false),
        (kind, false),
        (provider, false),
        (left, true),
        (id, false),
    ];
    table(columns, &end::rows(servers, engine))
}

impl Answer for Downed {
    fn text(&self) -> String {
        self.text()
    }
}
