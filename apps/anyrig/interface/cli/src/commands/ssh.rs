//! `anyrig ssh`: a shell on a server, in the person's own terminal.

use std::io::{self, IsTerminal};

use anyrig_access::{Host, Stands};
use anyrig_actions::{Engine, find, given};
use anyrig_base::home::Home;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::{clean, span},
};
use jiff::{SignedDuration, Timestamp};

use crate::{commands::PROVIDERS, output::Output};

/// How long before the end the person is told.
const WARN: SignedDuration = SignedDuration::from_mins(10);

#[derive(Debug, clap::Args)]
pub(crate) struct Ssh {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
}

/// Gives the code that the shell ended with.
pub(crate) fn run(ssh: &Ssh, output: Output) -> Result<u8, Refusal> {
    let has_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if output.json || !has_terminal {
        return Err(Refusal::new(
            Cause::Usage,
            "A shell needs a person at a terminal",
            format!(
                "Run one command instead: anyrig exec {} -- <command>",
                ssh.server
            ),
        ));
    }
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let record = find::to_work_on(&engine, &ssh.server)?.on_record(&engine)?;
    let host = engine.host(&record);
    let mut watch = Watch::over(&host, &engine, output)?;
    engine.find_again(&record);
    let home = if record.own_server().is_some() {
        "your home there"
    } else {
        "the home there"
    };
    anyrig_actions::run(async {
        let stands = match host.stands().await {
            Ok(stands) => stands,
            // Without a connection there is no shell either.
            Err(why) if matches!(why.cause, Cause::NoConnection | Cause::HostKey) => {
                return Err(why);
            }
            // Somebody has to be able to look at what is wrong there.
            Err(why) => {
                output.note(&format!(
                    "the shell opens in {home} and not in the folder of the last push. {}",
                    why.message
                ));
                Stands::InTheHome
            }
        };
        host.shell(&stands, || {
            if let Some(watch) = &mut watch {
                watch.look();
            }
        })
        .await
    })
}

/// Tells the person once that the server ends soon.
struct Watch<'e> {
    engine: &'e Engine,
    output: Output,
    id: String,
    name: String,
    end: Timestamp,
    is_told: bool,
}

impl<'e> Watch<'e> {
    /// Nothing for one of the person's own servers, which has no end.
    fn over(host: &Host<'_>, engine: &'e Engine, output: Output) -> Result<Option<Self>, Refusal> {
        let name = clean(&host.record.name);
        let now = engine.now();
        let Some(end) = host.end()? else {
            output.note(&format!("{name} is your own server, so it has no end"));
            return Ok(None);
        };
        output.note(&engine.runs_until(&name, end));
        Ok(Some(Self {
            engine,
            output,
            id: host.record.id.to_string(),
            name,
            end,
            is_told: end.duration_since(now) <= WARN,
        }))
    }

    fn look(&mut self) {
        let now = self.engine.now();
        if self.is_told || self.end.duration_since(now) > WARN {
            return;
        }
        // It may have been extended meanwhile, from another terminal.
        let row = self.id.parse().ok().map(|id| self.engine.store.get(&id));
        if let Some(Ok(Some(Row::Sound(record)))) = row
            && let Some(end) = record.server().and_then(|server| server.proved_end)
        {
            self.end = end;
        }
        let left = self.end.duration_since(now);
        if left > WARN {
            return;
        }
        self.is_told = true;
        // The terminal is the shell's now, so a line has to go back to its beginning by itself.
        self.output.note_in_a_shell(&format!(
            "{} ends by itself in {}. More time, from another terminal: anyrig extend {} --for 1h",
            self.name,
            span(left),
            self.id
        ));
    }
}
