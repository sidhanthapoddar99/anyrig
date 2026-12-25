//! `anyrig pools`: servers that are kept ready.

use std::io::{self, IsTerminal};

use anyrig_actions::{Engine, given, project::is_as_seen};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_fleets::pool::{self, Listed, PlanView, PoolState, PoolView};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::{clean, count, price},
};
use clap::Subcommand;

use crate::{
    ask::Consent,
    commands::{
        PROVIDERS,
        fleets::{known, left, wrong},
    },
    lasting::stops_twice,
    output::{Answer, Output},
    signals,
    table::{NONE, facts, table_of_used},
};

#[derive(Debug, clap::Args)]
pub(crate) struct Pools {
    #[command(subcommand)]
    command: Option<PoolsCommand>,
}

#[derive(Debug, Subcommand)]
enum PoolsCommand {
    /// Turn a pool on. It shows what waiting costs and the most it can cost a day, and asks
    On {
        /// The pool's name in config.toml
        #[arg(value_parser = given::word)]
        pool: String,
        /// Show what it would keep and what that costs, and start nothing
        #[arg(long)]
        dry_run: bool,
        /// Turn it on without a question
        #[arg(long, conflicts_with = "dry_run")]
        yes: bool,
    },
    /// Turn a pool off, and end the servers that wait. Those in use go on
    Off {
        /// The pool's name
        #[arg(value_parser = given::word)]
        pool: String,
        /// Do it without a question
        #[arg(long)]
        yes: bool,
    },
}

pub(crate) fn run(pools: &Pools, output: Output) -> Result<(), Refusal> {
    match &pools.command {
        None => {
            let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
            list(&engine, output)
        }
        Some(PoolsCommand::On { pool, dry_run, yes }) => on(pool, *dry_run, *yes, output),
        Some(PoolsCommand::Off { pool, yes }) => off(pool, *yes, output),
    }
}

fn list(engine: &Engine, output: Output) -> Result<(), Refusal> {
    super::carry_on(engine);
    output.answer(&pool::listed(engine)?)
}

/// Only a person turns a pool on. It starts servers from then on without a question, and a program may start one
/// only under the limits of a project file, which no pool has.
fn a_person(output: Output) -> Result<(), Refusal> {
    if !output.json && io::stdin().is_terminal() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::NotOptedIn,
        "A pool is turned on by a person at a terminal, or on a page of anyrig",
        "Run it in a terminal without --json. To see what it would cost: --dry-run",
    ))
}

fn on(name: &str, dry_run: bool, yes: bool, output: Output) -> Result<(), Refusal> {
    if !dry_run {
        a_person(output)?;
    }
    let consent = match dry_run {
        true => None,
        false => Some(Consent::of(yes, output)?),
    };
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    anyrig_actions::run(async {
        if consent.is_some() {
            for one in engine.settle(&[]).await? {
                if !output.json {
                    output.note(&one.text());
                }
            }
        }
        let plan = pool::plan(&engine, name).await?;
        let view = PlanView::of(&engine, &plan)?;
        let Some(consent) = consent else {
            output.answer(&Planned(view))?;
            if !output.json {
                output.note("this was a dry run, so nothing was turned on");
            }
            return Ok(());
        };
        output.print(&facts(&view.lines()));
        consent.ask(
            "Turn it on? From then on it starts servers without asking, up to that limit.",
            "it stays as it was",
        )?;
        is_as_seen(
            super::config(&engine.home)?.project.as_ref(),
            engine.config.project.as_ref(),
        )?;
        let on = pool::turn_on(&engine, &plan)?;
        output.note("starting its first servers. This can take a few minutes");
        // The first time the starts end what they started. The pool stays on.
        let asked = stops_twice(output, cut_off())?;
        let looked = pool::look(&engine, &on.id, &asked).await;
        super::carry_on(&engine);
        looked?;
        list(&engine, output)?;
        output.note("the background service fills it up again");
        Ok(())
    })
}

fn cut_off() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was cut off. The pool is on, and some of its servers may still be starting",
        "See it: anyrig pools. Turn it off: anyrig pools off <pool>",
    )
}

fn those_that_wait(number: usize) -> String {
    let wait = if number == 1 { "waits" } else { "wait" };
    format!("{} that {wait}", count(number, "server"))
}

fn off(name: &str, yes: bool, output: Output) -> Result<(), Refusal> {
    let consent = Consent::of(yes, output)?;
    let engine = Engine::to_look(PROVIDERS, Home::open()?)?;
    let view = pool::one(&engine, name)?;
    if view.state == PoolState::Off {
        return list(&engine, output);
    }
    if !output.json {
        output.print(&facts(&[
            ("Pool", view.name.clone()),
            ("This ends", those_that_wait(view.waiting.len())),
            ("These go on", format!("{} in use", view.in_use)),
        ]));
        consent.ask("Turn it off?", "it stays on")?;
    }
    anyrig_actions::run(async {
        let off = pool::turn_off(&engine, name)?;
        let ids: Vec<_> = view.waiting.iter().map(|one| one.id.clone()).collect();
        signals::watch(output, move || Some(anyrig_actions::end::cut_off(&ids)))?;
        let looked = pool::look(&engine, &off.id, &Asked::default()).await?;
        if looked.is_some_and(|pool| pool.state != PoolState::Off) {
            return Err(Refusal::new(
                Cause::CannotTell,
                "Some of its servers are not confirmed as gone",
                format!("Ask again: anyrig pools off {name}"),
            ));
        }
        list(&engine, output)
    })
}

/// What it would be, for a person and for a program.
#[derive(serde::Serialize)]
#[serde(transparent)]
struct Planned(PlanView);

impl Answer for Planned {
    fn text(&self) -> String {
        facts(&self.0.lines())
    }
}

impl Answer for Listed {
    fn text(&self) -> String {
        if self.pools.is_empty() && self.problems.is_empty() {
            return "config.toml has no pool. See how to describe one: anyrig pools --help\n"
                .to_owned();
        }
        let columns = [
            ("Pool", false),
            ("State", false),
            ("Type", false),
            ("Ready", true),
            ("In use", true),
            ("Idle limit", true),
            ("Waiting costs", true),
            ("Spent in 24h", true),
            ("Of it waiting", true),
            ("Limit", true),
            ("Ends", true),
        ];
        let row = |one: &PoolView| {
            [
                one.name.clone(),
                one.state.word().to_owned(),
                one.server_type
                    .clone()
                    .unwrap_or_else(|| "by its need".to_owned()),
                format!("{} of {}", one.ready, one.wanted),
                one.in_use.to_string(),
                one.idle.clone(),
                price(one.price_per_hour),
                if one.id.is_some() {
                    known(one.spent)
                } else {
                    NONE.to_owned()
                },
                if one.id.is_some() {
                    known(one.spent_waiting)
                } else {
                    NONE.to_owned()
                },
                known(one.day),
                one.end
                    .map_or_else(|| NONE.to_owned(), |end| left(end, self.read_at)),
            ]
        };
        let mut text = table_of_used(columns, &self.pools.iter().map(row).collect::<Vec<_>>());
        for one in &self.pools {
            if let Some(why) = &one.why {
                text.push_str(&format!("\n{}: {}\n", clean(&one.name), clean(why)));
            }
        }
        text + &wrong(&self.problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_server_waits_and_several_wait() {
        let said = [0, 1, 2].map(those_that_wait);
        assert_eq!(
            said,
            [
                "0 servers that wait",
                "1 server that waits",
                "2 servers that wait"
            ]
        );
    }
}
