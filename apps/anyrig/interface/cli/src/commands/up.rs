//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::sync::Arc;

use anyrig_actions::{
    Engine, given,
    start::{Outcome, Rented, STOPPING, Wanted, agreed, cut_off, says},
};
use anyrig_base::{home::Home, steps};
use anyrig_config::Config;
use anyrig_lifecycle::{Lifecycle, Stop};
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::Capacity};
use clap::ValueEnum;
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::PROVIDERS,
    output::{Answer, Output},
    signals,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Up {
    /// The provider's own word for the size of the server, such as t3.small
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// The account in config.toml that pays. The default is defaults.account
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    account: Option<String>,
    /// Where it runs. The default is the region of the account in config.toml
    #[arg(long, value_parser = given::word)]
    region: Option<String>,
    /// How it is paid for. A spot server is cheaper, and the provider may take it back at any time
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    capacity: How,
    /// When it ends by itself, counted from now: 2h, or 90m. An hour at least. The default is
    /// defaults.hours in config.toml
    #[arg(long = "for", value_name = "TIME", value_parser = given::time)]
    time: Option<SignedDuration>,
    /// Refuse when it could cost more than this until its end
    #[arg(long, value_name = "DOLLARS", value_parser = given::dollars)]
    max_usd: Option<Usd>,
    /// A key for this request. Asking again with it gives the same server back and starts no second one
    #[arg(long, value_parser = given::word)]
    key: Option<String>,
    /// What to call it. The default is its type and four random letters
    #[arg(long, value_parser = given::name)]
    name: Option<String>,
    /// What it is for, in your own words
    #[arg(long, value_name = "TEXT", value_parser = given::word)]
    description: Option<String>,
    /// The project it belongs to
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    project: Option<String>,
    /// A label to find it by. Give the option again for another one
    #[arg(long = "label", value_name = "NAME=VALUE", value_parser = given::label)]
    labels: Vec<(String, String)>,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum How {
    OnDemand,
    Spot,
}

pub(crate) fn run(up: &Up, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), PROVIDERS.names)?;
    let request = up.wanted().request(&config);
    let (account, request) = request.map_err(|wrong| wrong.refusal)?;
    let login = &config.accounts[&account];
    // Before the first record, so that a provider that is not built yet leaves nothing behind.
    let provider = (PROVIDERS.open)(&login.provider, &login.profile, home.root())?;
    let consent = match up.dry_run {
        true => None,
        false => Some(Consent::of(up.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let say = |progress| {
        if !output.json {
            output.note(says(progress));
        }
    };
    let life = Lifecycle {
        progress: &say,
        ..engine.life(&*provider)
    };
    anyrig_actions::run(async {
        let Some(consent) = consent else {
            let quote = life.quote(&request).await?;
            output.answer(&Rented::planned(quote, account, &engine)?)?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        let settled = engine.settle().await?;
        let mut agreed_to = None;
        if !output.json {
            for one in &settled {
                output.note(&one.text());
            }
            let quote = life.quote(&request).await?;
            let plan = Rented::planned(quote.clone(), account.clone(), &engine)?;
            output.print(&plan.text());
            if !quote.is_reused {
                consent.ask("Start it?", "nothing was started")?;
                output.note("starting. This can take a few minutes. Ctrl+C ends what was started");
            }
            agreed_to = Some(quote);
        }
        steps::reached("up.agreed");
        let stop = Arc::new(Stop::default());
        let told = stop.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let started = match agreed_to {
            Some(quote) => agreed(&life, request, &quote, &stop).await?,
            None => life.start_until(&request, &stop).await?,
        };
        output.answer(&Rented::done(started, account, settled, &engine)?)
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
    Some(cut_off(stop.server()))
}

impl Up {
    fn wanted(&self) -> Wanted {
        Wanted {
            account: self.account.clone(),
            server_type: self.server_type.clone(),
            region: self.region.clone(),
            capacity: match self.capacity {
                How::OnDemand => Capacity::OnDemand,
                How::Spot => Capacity::Spot,
            },
            time: self.time,
            max_usd: self.max_usd,
            key: self.key.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            project: self.project.clone(),
            labels: self.labels.clone(),
        }
    }
}

impl Answer for Rented {
    fn text(&self) -> String {
        if self.is_new_plan() {
            return facts(&self.plan());
        }
        let id = self.id.as_ref().map(RecordId::as_str).unwrap_or_default();
        let says = self.says();
        match self.outcome {
            Outcome::Planned => format!("{says}\n"),
            Outcome::Started => format!(
                "\n{says}\nIts ID is {id}.\nOpen a shell on it: anyrig ssh {id}\nEnd it sooner: anyrig down \
                 {id}\n"
            ),
            Outcome::Reused => format!("\n{says}\nEnd it sooner: anyrig down {id}\n"),
        }
    }
}
