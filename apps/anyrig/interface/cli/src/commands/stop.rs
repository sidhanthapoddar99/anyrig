//! `anyrig stop`: ends a command that was left running on a server.

use anyrig_access::Remains;
use anyrig_actions::{
    Engine, given,
    own::stop::{self, Stopping},
};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Body,
    words::{clean, count, span},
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
pub(crate) struct Stop {
    /// The ID of the run, as anyrig ps and anyrig history show it
    #[arg(
        value_name = "RUN",
        required_unless_present = "all_on",
        conflicts_with = "all_on"
    )]
    run: Option<RecordId>,
    /// End every open command of this computer on this server
    #[arg(long, value_name = "SERVER", value_parser = given::word)]
    all_on: Option<String>,
    /// End nothing, and only close the run here, because you looked at the server and nothing of it is left. For a
    /// run of which the server cannot tell that, such as on a Mac
    #[arg(long, conflicts_with = "all_on")]
    close: bool,
    /// End it without a question
    #[arg(long)]
    yes: bool,
}

/// The commands that were ended.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Halted {
    pub(crate) runs: Vec<Halt>,
    /// They were only closed here, for the words to a person.
    #[serde(skip)]
    only_closed: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Halt {
    pub(crate) id: RecordId,
    pub(crate) server: RecordId,
    pub(crate) server_name: String,
    /// The server has started again since the command began, so nothing of it was left to end.
    pub(crate) server_had_restarted: bool,
}

pub(crate) fn run(stop: &Stop, output: Output) -> Result<(), Refusal> {
    let consent = Consent::of(stop.yes, output)?;
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    if let (Some(run), true) = (&stop.run, stop.close) {
        consent.ask(
            "Close it here? What still runs of it on the server goes on, and anyrig forgets about it.",
            "it stays open",
        )?;
        return closed(&engine, run, output);
    }
    let all = match (&stop.run, &stop.all_on) {
        (Some(run), _) => vec![stop::one(&engine, run)?],
        (None, Some(server)) => stop::all_on(&engine, server)?,
        (None, None) => Vec::new(),
    };
    if !output.json && !all.is_empty() {
        output.print(&listed(&all, &engine));
        let question = if all.len() == 1 {
            "End it?"
        } else {
            "End them?"
        };
        consent.ask(question, "nothing was ended")?;
        output.note("ending. This returns once the server says that nothing of it is left");
    }
    // All of them are on one server, so one way leads to each.
    let host = all.first().map(|first| {
        engine.find_again(&first.server);
        engine.host(&first.server)
    });
    let ended = anyrig_actions::run(async {
        let mut ended = Vec::new();
        for (one, host) in all.iter().zip(host.iter().cycle()) {
            ended.push((one, stop::stop(host, &one.run.id).await));
        }
        Ok::<_, Refusal>(ended)
    })?;
    let (mut runs, mut failed) = (Vec::new(), Vec::new());
    for (one, ended) in ended {
        match ended {
            Ok(stopped) => runs.push(Halt {
                id: stopped.record.id,
                server: one.server.id.clone(),
                server_name: one.server.name.clone(),
                server_had_restarted: stopped.remains == Remains::Restarted,
            }),
            Err(why) => failed.push(why),
        }
    }
    if let Some(news) = host.and_then(|host| host.news()) {
        output.note(&news);
    }
    let Some(first) = failed.first() else {
        return output.answer(&Halted {
            runs,
            only_closed: false,
        });
    };
    // None of them hides the others: what may still run is what a person has to hear.
    let all: Vec<_> = failed.iter().map(|why| why.message.as_str()).collect();
    let cause = if failed.iter().any(|why| why.cause == Cause::CannotTell) {
        Cause::CannotTell
    } else {
        first.cause
    };
    let ended = match runs.len() {
        0 => String::new(),
        many => format!(" {} ended.", count(many, "run")),
    };
    Err(Refusal::new(
        cause,
        format!("{}.{ended}", all.join(". ").trim_end_matches('.')),
        first.fix.clone(),
    ))
}

fn closed(engine: &Engine, id: &RecordId, output: Output) -> Result<(), Refusal> {
    let run = stop::close(engine, id)?;
    let Body::Run(its) = run.body else {
        return Err(Refusal::internal("The record of a run is no run"));
    };
    output.answer(&Halted {
        runs: vec![Halt {
            id: run.id,
            server: its.server,
            server_name: run.account.profile,
            server_had_restarted: false,
        }],
        only_closed: true,
    })
}

fn listed(all: &[Stopping], engine: &Engine) -> String {
    let now = engine.now();
    let columns = [
        ("This ends", false),
        ("On", false),
        ("Age", true),
        ("Run", false),
    ];
    let rows: Vec<_> = all
        .iter()
        .map(|one| {
            let command = match &one.run.body {
                Body::Run(run) => run.command.join(" "),
                _ => String::new(),
            };
            [
                command,
                one.server.name.clone(),
                span(now.duration_since(one.run.created_at)),
                one.run.id.to_string(),
            ]
        })
        .collect();
    table(columns, &rows)
}

impl Answer for Halted {
    fn text(&self) -> String {
        if self.runs.is_empty() {
            return "No command of this computer is open there.\n".to_owned();
        }
        let line = |one: &Halt| {
            let name = clean(&one.server_name);
            if self.only_closed {
                format!(
                    "Run {} on {name} is closed here. Nothing was ended there, and nobody saw its end.\n",
                    one.id
                )
            } else if one.server_had_restarted {
                format!(
                    "{name} had started again, so nothing of run {} was left.\n",
                    one.id
                )
            } else {
                format!(
                    "Run {} on {name} has ended, with everything it had started.\n",
                    one.id
                )
            }
        };
        self.runs.iter().map(line).collect()
    }
}
