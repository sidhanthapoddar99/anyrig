//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::{
    io::{self, IsTerminal},
    sync::Arc,
};

use anyrig_actions::{
    ANY, Asking, Engine, Settled,
    choose::{UseOwn, Wish, choose},
    given,
    project::is_as_seen,
    start::{Outcome, Rented, STOPPING, Wanted, agreed, cut_off, says},
};
use anyrig_base::{home::Home, steps};
use anyrig_catalog::need::Need;
use anyrig_config::Config;
use anyrig_lifecycle::{Lifecycle, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::Capacity,
};
use clap::ValueEnum;
use jiff::SignedDuration;

use crate::{
    ask::Consent,
    commands::{
        PROVIDERS,
        choose::{Paid, Place},
    },
    output::{Answer, Output},
    signals,
    table::facts,
};

#[derive(Debug, clap::Args)]
pub(crate) struct Up {
    /// The provider's own word for the size of the server, such as t3.small
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// What it needs instead of a type: cpus=32,mem=64G. It takes the best machine that certainly has all of it, at
    /// the default account or, without one, at any. See it first: anyrig choose --need cpus=32,mem=64G
    #[arg(long, conflicts_with = "server_type")]
    need: Option<Need>,
    #[command(flatten)]
    place: Place,
    /// Start nothing when one of your own servers has what the job needs
    #[arg(long, requires = "need")]
    own_too: bool,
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
    let is_chosen = up.is_chosen();
    if !is_chosen {
        // A mistake is said before anybody is asked. Where anyrig chooses, the type is not known yet.
        let (account, _) = up
            .wanted()
            .request(&config)
            .map_err(|wrong| wrong.refusal)?;
        let login = &config.accounts[&account];
        // Before the first record, so that a provider that is not built yet leaves nothing behind.
        (PROVIDERS.open)(&login.provider, &login.profile, home.root())?;
    }
    let consent = match up.dry_run {
        true => None,
        false => Some(Consent::of(up.yes, output)?),
    };
    let engine = Engine::open(PROVIDERS, home, config)?;
    // What an earlier program left halfway still has money set aside, so it is settled before anything is held
    // against the caps. A dry run changes nothing.
    let settled = match consent {
        Some(_) => anyrig_actions::run(engine.settle())?,
        None => Vec::new(),
    };
    if !output.json {
        for one in &settled {
            output.note(&one.text());
        }
    }
    let mut wanted = up.wanted();
    let mut chosen = None;
    if is_chosen {
        // A program and --yes expect a rented server with an ID and an end, so they get an own one only when
        // they ask for that.
        let is_person = consent == Some(Consent::Ask);
        let mut its = choose(&engine, PROVIDERS, &up.wish(up.own_too || is_person))?;
        if let Some(mut own) = its.clone().own() {
            // It runs already, so there is nothing to start and nothing to pay.
            if up.own_too || !is_person {
                own.chosen.notes.extend(settled.iter().map(Settled::text));
                return output.answer(&own);
            }
            output.print(&own.text());
            Consent::Ask.ask("Rent the next best machine instead?", "nothing was started")?;
            its = choose(&engine, PROVIDERS, &up.wish(false))?;
        }
        its.put_into(&mut wanted);
        chosen = Some(its);
    }
    let chosen = chosen.as_ref();
    let asked = wanted.request(&engine.config);
    let (account, request) = asked.map_err(|wrong| wrong.refusal)?;
    let login = &engine.config.accounts[&account];
    let provider = engine.provider(&login.provider, &login.profile)?;
    let failed = |why| match chosen {
        Some(chosen) => chosen.failed(&engine, why, up.max_usd),
        None => why,
    };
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
            let quote = life.quote(&request).await.map_err(failed)?;
            let plan = Rented::planned(quote, account, &engine)?;
            output.answer(&plan.because(chosen))?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        let mut agreed_to = None;
        if !output.json {
            let quote = life.quote(&request).await.map_err(failed)?;
            let plan = Rented::planned(quote.clone(), account.clone(), &engine)?.because(chosen);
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
            Some(quote) => agreed(&life, request, &quote, &stop).await,
            None => life.start_until(&request, &stop).await,
        };
        let started = started.map_err(failed)?;
        if let Some(chosen) = chosen
            && let Err(why) = chosen.keep(&engine, &started)
            && !output.json
        {
            // The server runs, so the note about it may not take the answer away.
            output.note(&format!("why it runs there was not kept: {}", why.message));
        }
        let rented = Rented::done(started, account, settled, &engine)?;
        output.answer(&rented.because(chosen))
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
fn opted_in(config: &Config, output: Output) -> Result<(), Refusal> {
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
    /// Whether something is left for anyrig to choose. With a type, an account and a region nothing is.
    fn is_chosen(&self) -> bool {
        let place = &self.place;
        let is_any = |word: &Option<String>| word.as_deref() == Some(ANY);
        self.need.is_some()
            || is_any(&place.account)
            || is_any(&place.region)
            || place.near.is_some()
            || place.traffic_out.is_some()
            || place.capacity == Paid::Any
    }

    fn wish(&self, own_too: bool) -> Wish {
        let place = &self.place;
        Wish {
            need: self.need.clone(),
            server_type: self.server_type.clone(),
            account: place.account.clone(),
            region: place.region.clone(),
            near: place.near.clone(),
            capacity: place.capacity.allowed(),
            time: self.time,
            traffic_out_gib: place.traffic_out,
            max_usd: self.max_usd,
            key: self.key.clone(),
            own_too,
            asking: Asking::WhenOld,
            more: self.wanted().options(),
        }
    }

    fn wanted(&self) -> Wanted {
        Wanted {
            account: self.place.account.clone(),
            server_type: self.server_type.clone(),
            region: self.place.region.clone(),
            capacity: match self.place.capacity {
                Paid::Spot => Capacity::Spot,
                Paid::OnDemand | Paid::Any => Capacity::OnDemand,
            },
            time: self.time,
            traffic_out_gib: self.place.traffic_out,
            max_usd: self.max_usd,
            key: self.key.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            project: self.project.clone(),
            labels: self.labels.clone(),
        }
    }
}

impl Answer for UseOwn {
    fn text(&self) -> String {
        format!(
            "{}\n\nNothing was started. Use it: anyrig exec {} -- <command>\n",
            self.chosen.reason, self.server
        )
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
                "\n{says}\n{}Its ID is {id}.\nOpen a shell on it: anyrig ssh {id}\nEnd it sooner: anyrig down \
                 {id}\n",
                self.why()
            ),
            Outcome::Reused => format!("\n{says}\nEnd it sooner: anyrig down {id}\n"),
        }
    }
}
