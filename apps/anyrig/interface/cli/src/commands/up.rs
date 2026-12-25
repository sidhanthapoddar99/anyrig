//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::{
    io::{self, IsTerminal},
    sync::Arc,
};

use anyrig_actions::{
    Engine, given,
    kept::find::{of_project, to_start_from},
    need::Need,
    project::is_as_seen,
    start::{Outcome, Rented, STOPPING, Wanted, agreed, cut_off, says},
    types::{Wish, cheapest},
};
use anyrig_base::{home::Home, steps};
use anyrig_config::Config;
use anyrig_lifecycle::{Lifecycle, Request, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    money::Usd,
    server::Capacity,
    words::{clean, span},
};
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
    /// What it needs instead of a type: cpus=32,mem=64G. It takes the cheapest type that certainly has all of
    /// it. See what fits: anyrig types --need cpus=32,mem=64G
    #[arg(long, conflicts_with = "server_type")]
    need: Option<Need>,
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
    /// Start it from this snapshot, by its name or its ID, instead of a plain system
    #[arg(long, value_name = "SNAPSHOT", value_parser = given::word, conflicts_with = "image")]
    from: Option<String>,
    /// Start it from the newest image of this name. The default is the image of the project's anyrig.toml
    #[arg(long, value_name = "IMAGE", value_parser = given::word)]
    image: Option<String>,
    /// Show what it would start and what that costs, and start nothing
    #[arg(long)]
    dry_run: bool,
    /// Start it without a question
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum How {
    OnDemand,
    Spot,
}

impl How {
    pub(crate) const fn capacity(self) -> Capacity {
        match self {
            Self::OnDemand => Capacity::OnDemand,
            Self::Spot => Capacity::Spot,
        }
    }
}

pub(crate) fn run(up: &Up, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = super::config(&home)?;
    opted_in(&config, output)?;
    let (account, region) = up.wanted().place(&config).map_err(|wrong| wrong.refusal)?;
    // A mistake is said before anybody is asked. With a need the type is not known yet.
    if up.need.is_none() {
        up.wanted()
            .request(&config)
            .map_err(|wrong| wrong.refusal)?;
    }
    let login = &config.accounts[&account];
    // Before the first record, so that a provider that is not built yet leaves nothing behind.
    let provider = (PROVIDERS.open)(&login.provider, &login.profile, home.root())?;
    let consent = match up.dry_run {
        true => None,
        false => Some(Consent::of(up.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    let request = up.request(&engine, &engine.life(&*provider), &region, output)?;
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
                // The answer may have taken a while, and it was about the file that was in force then.
                let now = super::config(&engine.home)?.project;
                is_as_seen(now.as_ref(), engine.config.project.as_ref())?;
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

/// A program may only start a server where somebody has said so in the project itself. A person at a terminal
/// needs nobody's leave but their own config.
pub(super) fn opted_in(config: &Config, output: Output) -> Result<(), Refusal> {
    let is_program = output.json || !io::stdin().is_terminal();
    if !is_program || config.project.is_some() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::NotOptedIn,
        "A program asked for a server, and there is no anyrig.toml in this folder or above it that lets \
         programs start any",
        "Write an anyrig.toml into the project's folder with its name and the providers it may use. See how: \
         anyrig up --help",
    ))
}

impl Up {
    /// What is asked for, with the type that a need comes to.
    fn request(
        &self,
        engine: &Engine,
        life: &Lifecycle<'_>,
        region: &str,
        output: Output,
    ) -> Result<Request, Refusal> {
        let mut wanted = self.wanted();
        wanted.from = self.source(engine, output)?;
        if let Some(need) = &self.need {
            let wish = Wish {
                need,
                region,
                capacity: wanted.capacity,
                key: self.key.as_deref(),
            };
            let its = cheapest(life, wish);
            let its = anyrig_actions::run(its)?;
            if !output.json {
                output.note(&format!(
                    "{its} is the cheapest type in {region} with {}",
                    need.text()
                ));
            }
            wanted.server_type = Some(its);
        }
        let request = wanted.request(&engine.config);
        Ok(request.map_err(|wrong| wrong.refusal)?.1)
    }

    /// The snapshot or image that it starts from. A name that means none is refused, and never becomes a plain start.
    fn source(&self, engine: &Engine, output: Output) -> Result<Option<RecordId>, Refusal> {
        let record = match (&self.from, &self.image) {
            (Some(name), _) => Some(to_start_from(engine, What::Snapshot, name)?),
            (None, Some(name)) => Some(to_start_from(engine, What::Image, name)?),
            (None, None) => of_project(engine)?,
        };
        let Some(record) = record else {
            return Ok(None);
        };
        if !output.json {
            let what = record.kept().map_or(What::Image, |kept| kept.what);
            let age = span(engine.now().duration_since(record.created_at));
            let (word, name) = (what.word(), clean(&record.name));
            output.note(&format!(
                "it starts from {word} {name}, {}, made {age} ago",
                record.id
            ));
            let built = record.kept().and_then(|kept| kept.built.as_ref());
            if built.is_some_and(|built| !built.is_tried) {
                output.note("no server from this image has worked yet");
            }
        }
        Ok(Some(record.id))
    }

    fn wanted(&self) -> Wanted {
        Wanted {
            account: self.account.clone(),
            server_type: self.server_type.clone(),
            region: self.region.clone(),
            capacity: self.capacity.capacity(),
            time: self.time,
            max_usd: self.max_usd,
            key: self.key.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            project: self.project.clone(),
            labels: self.labels.clone(),
            from: None,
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
