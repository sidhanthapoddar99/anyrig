//! `anyrig snapshot`: the disk of a server as it was at one moment, to go on from later.

use anyrig_actions::{
    Engine, Login, find, given,
    kept::{
        given::size,
        make::{Kept, WantedSnapshot, make},
    },
};
use anyrig_base::home::Home;
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::What,
};
use clap::Subcommand;
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::{
        PROVIDERS,
        kept::{self, Keep, KeepFor, Rm, Which},
    },
    output::{Answer, Output},
    renting::opted_in,
};

/// How long a command waits for a snapshot whose server is to end after it.
const READY: SignedDuration = SignedDuration::from_hours(3);

#[derive(Debug, Subcommand)]
pub(crate) enum Snapshot {
    /// Keep the disk of a server as it is now. It shows the price first, and asks
    Make(Make),
    /// List the snapshots of this computer, what they cost and their dates
    Ls(Which),
    /// Move its date
    Keep(Keep),
    /// Delete a snapshot, and wait until its provider says that it is gone
    Rm(Rm),
}

#[derive(Debug, clap::Args)]
pub(crate) struct Make {
    /// The server, by its name or its ID
    #[arg(value_name = "SERVER", value_parser = given::word)]
    server: String,
    /// What to call it. The default is the server's name and the day
    #[arg(long, value_parser = given::name)]
    name: Option<String>,
    #[command(flatten)]
    time: KeepFor,
    /// The size of the disk, such as 30G, for a provider that does not say it
    #[arg(long, value_name = "SIZE", value_parser = size)]
    most: Option<u64>,
    /// End the server once the snapshot is ready. When the snapshot fails, the server stays
    #[arg(long)]
    and_end: bool,
    /// Show what it would keep and what that costs, and keep nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

pub(crate) fn run(snapshot: &Snapshot, output: Output) -> Result<(), Refusal> {
    match snapshot {
        Snapshot::Make(its) => make_it(its, output),
        Snapshot::Ls(its) => kept::ls(What::Snapshot, its, output),
        Snapshot::Keep(its) => kept::keep(What::Snapshot, its, output),
        Snapshot::Rm(its) => kept::rm(What::Snapshot, its, output),
    }
}

fn make_it(its: &Make, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let consent = match its.dry_run {
        true => None,
        false => Some(Consent::of(its.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let server = find::to_keep(&engine, &its.server)?;
    let provider = engine.provider(&server.account.provider, &server.account.profile)?;
    let wanted = WantedSnapshot {
        name: its.name.clone(),
        most: its.most,
        until: its.time.until(),
    };
    anyrig_actions::run(async {
        let keeping = engine.keeping(&*provider);
        let ask = wanted.ask(&engine, &*provider, &server).await?;
        let Some(consent) = consent else {
            output.answer(&Kept::planned(keeping.quote(&ask).await?, &engine)?)?;
            if !output.json {
                output.note("this was a dry run, so nothing was kept");
            }
            return Ok(());
        };
        let pays = Login {
            provider: &server.account.provider,
            profile: &server.account.profile,
        };
        let settled = engine.look_first(pays).await?;
        let mut agreed = None;
        if !output.json {
            for one in &settled {
                output.note(&one.text());
            }
            let plan = Kept::planned(keeping.quote(&ask).await?, &engine)?;
            output.print(&plan.text());
            output.note(
                "the disk is kept as it is at that moment, as after a power cut. Stop programs that write to it",
            );
            consent.ask("Keep it?", "nothing was kept")?;
            agreed = Some(plan.per_month);
        }
        let mut kept = make(&engine, &keeping, &ask, agreed, settled).await?;
        if its.and_end {
            let id = kept.id.clone();
            let id = id.ok_or_else(|| Refusal::internal("A snapshot without an ID"))?;
            if !output.json {
                output.note("waiting until the snapshot is ready, before the server ends");
            }
            let ready = keeping.wait_until_ready(&id, READY).await.map_err(|why| {
                Refusal::new(
                    Cause::CannotTell,
                    format!(
                        "{}. The server was not ended",
                        why.message.trim_end_matches('.')
                    ),
                    format!("{}. The server still ends at its own time", why.fix),
                )
            })?;
            kept = Kept::done(ready, kept.settled, &engine)?;
            engine.life(&*provider).end(&server.id).await?;
        }
        output.answer(&kept)?;
        if !output.json && its.and_end {
            output.note("the server is ended, and its provider says that it is gone");
        }
        Ok(())
    })
}
