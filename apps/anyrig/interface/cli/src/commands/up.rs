//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::sync::Arc;

use anyrig_actions::{
    given,
    start::{STOPPING, cut_off, size},
};
use anyrig_lifecycle::Stop;
use anyrig_types::cause::Refusal;

use crate::{
    commands::pooled::{self, Asks},
    output::Output,
    renting::{Kind, Then},
    signals,
};

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Up {
    #[command(flatten)]
    kind: Kind,
    /// Take a server that waits in this pool. When none is ready, an ordinary one of the same kind is started. The pool
    /// says itself what its servers are, and with --for you see what more time costs
    #[arg(
        long,
        value_name = "NAME",
        value_parser = given::word,
        conflicts_with_all = [
            "dry_run", "max_usd", "count", "server_type", "need", "account", "region", "near", "capacity",
            "traffic_out", "from", "image",
        ]
    )]
    pool: Option<String>,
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
    let ordinary = match &up.pool {
        None => None,
        Some(pool) => {
            let ask = Asks {
                kind: &up.kind,
                key: up.key.as_deref(),
                yes: up.yes,
            };
            match pooled::take(&ask, pool, output)? {
                Some(ordinary) => Some(ordinary),
                None => return Ok(()),
            }
        }
    };
    let kind = ordinary.as_ref().unwrap_or(&up.kind);
    let size = size(up.count, up.at_least).map_err(|wrong| wrong.refusal)?;
    let then = || Then::of(up.dry_run, up.yes, output);
    let (renting, then) = kind.opens(up.key.as_deref(), size, output, then)?;
    anyrig_actions::run(async {
        let Then::Start(consent) = then else {
            output.answer(&renting.plan().await?)?;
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
        output.answer(&renting.done(started, agreed)?)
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
