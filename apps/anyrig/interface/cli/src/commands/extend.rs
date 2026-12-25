//! `anyrig extend`: a later end for a server that runs.

use anyrig_actions::{
    Engine, Login,
    extend::{Extended, cut_off, later},
    find, given,
};
use anyrig_base::home::Home;
use anyrig_types::cause::Refusal;
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output},
    signals,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Extend {
    /// The server's name or its ID
    #[arg(value_name = "NAME|ID", value_parser = given::word)]
    server: String,
    /// How much later than now planned it ends by itself: 1h, or 30m
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: SignedDuration,
    /// Show the new end and what it adds, and change nothing
    #[arg(long)]
    dry_run: bool,
    /// Do it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

pub(crate) fn run(extend: &Extend, output: Output) -> Result<(), Refusal> {
    let consent = match extend.dry_run {
        true => None,
        false => Some(Consent::of(extend.yes, output)?),
    };
    let home = Home::open()?;
    let config = super::config(&home)?;
    let engine = Engine::open(PROVIDERS, home, config)?;
    let mut server = find::one(&engine, &extend.server)?;
    if consent.is_some() {
        let pays = Login {
            provider: &server.provider,
            profile: &server.profile,
        };
        for one in anyrig_actions::run(engine.look_first(pays))? {
            if !output.json {
                output.note(&one.text());
            }
        }
        // It may have ended by itself.
        server = find::one(&engine, server.id.as_str())?;
    }
    let end = later(&engine, &server, extend.time)?;
    let provider = engine.provider(&server.provider, &server.profile)?;
    let life = engine.life(&*provider);
    let plan = Extended::planned(life.quote_extension(&server.id, end)?, &engine)?;
    let Some(consent) = consent else {
        output.answer(&plan)?;
        if !output.json {
            output.note("this was a dry run, so nothing was changed");
        }
        return Ok(());
    };
    if !output.json {
        output.print(&plan.text());
        consent.ask("Extend it?", "it keeps its old end")?;
    }
    anyrig_actions::run(async {
        let id = server.id.clone();
        signals::watch(output, move || Some(cut_off(&id)))?;
        let longer = life.extend(&server.id, end).await?;
        output.answer(&Extended::done(longer, &engine)?)
    })
}

impl Answer for Extended {
    fn text(&self) -> String {
        if self.planned {
            facts(&self.plan())
        } else {
            format!("\n{}\n", self.says())
        }
    }
}
