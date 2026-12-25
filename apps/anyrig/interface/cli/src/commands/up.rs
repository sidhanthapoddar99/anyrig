//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::sync::Arc;

use anyrig_actions::{
    given,
    start::{Rental, STOPPING, cut_off, size},
};
use anyrig_lifecycle::Stop;
use anyrig_types::cause::Refusal;

use crate::{
    output::Output,
    renting::{Kind, Then},
    signals,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Up {
    #[command(flatten)]
    kind: Kind,
    /// A key for this request. Asking again with it gives the same server back and starts no second one
    #[arg(long, value_parser = given::word)]
    key: Option<String>,
    /// Start this many servers of the same kind together. Their names are the name and a number, and all get the
    /// label group=<name>. The caps, --max-usd and --key count for all of them
    #[arg(long, value_name = "NUMBER", value_parser = given::number)]
    count: Option<u32>,
    /// How many of them will do. With room for fewer it starts none, and when fewer come up it ends all. The
    /// default is all of them
    #[arg(long, value_name = "NUMBER", value_parser = given::number, requires = "count")]
    at_least: Option<u32>,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

pub(crate) fn run(up: &Up, output: Output) -> Result<(), Refusal> {
    let size = size(up.count, up.at_least).map_err(|wrong| wrong.refusal)?;
    let then = || Then::of(up.dry_run, up.yes, output);
    let (renting, then) = up.kind.opens(up.key.as_deref(), size, output, then)?;
    anyrig_actions::run(async {
        let Then::Start(consent) = then else {
            output.answer(&renting.plan().await?.1)?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        let show = |plan: &str| output.print(plan);
        let agreed = renting.agree(consent, output, show, "").await?;
        let stop = Arc::new(Stop::default());
        let told = stop.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let started = renting.start(&agreed, &stop, output).await?;
        let (account, engine) = (&renting.account, &renting.engine);
        output.answer(&Rental::done(
            started,
            size,
            account,
            agreed.settled,
            engine,
        )?)
    })
}

/// The first time, the start ends what it has started. The second time, the program ends where it stands.
fn interrupted(stop: &Stop, output: Output) -> Option<Refusal> {
    if stop.ask() {
        if !output.json {
            output.note(STOPPING);
        }
        return None;
    }
    Some(cut_off(stop.servers()))
}
