//! What `anyrig up` and `anyrig run` share: the kind of server that is wanted, what it can cost, the question,
//! and the start.

use std::io::{self, IsTerminal};

use anyrig_actions::{
    Engine, Settled, beforehand, given,
    kept::find::{of_project, to_start_from},
    need::Need,
    project::is_as_seen,
    start::{Heard, Outcome, Rental, Wanted, agreed, unseen},
    types::{Wish, cheapest},
};
use anyrig_base::{home::Home, steps};
use anyrig_config::Config;
use anyrig_lifecycle::{GroupQuote, Lifecycle, Request, Size, StartedGroup, Stop};
use anyrig_provider_contract::Provider;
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
    commands::{self, PROVIDERS},
    output::{Answer, Output},
    table::facts,
};

/// The kind of server that is wanted, and what it may cost.
#[derive(Debug, clap::Args)]
pub(crate) struct Kind {
    /// The provider's own word for the size of the server, such as t3.small
    #[arg(long = "type", value_name = "TYPE", value_parser = given::word)]
    server_type: Option<String>,
    /// What it needs instead of a type: cpus=32,mem=64G. It takes the cheapest type that certainly has all of
    /// it, or before that one with a free place in a reservation of the account. See what fits: anyrig types
    /// --need cpus=32,mem=64G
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

/// How the request goes on once it is known what it would start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    /// Only show it.
    Show,
    Start(Consent),
}

impl Then {
    pub(crate) fn of(dry_run: bool, yes: bool, output: Output) -> Result<Self, Refusal> {
        if dry_run {
            Ok(Self::Show)
        } else {
            Consent::of(yes, output).map(Self::Start)
        }
    }
}

/// A request that nothing is wrong with, as far as that can be told before anybody is asked.
pub(crate) struct Renting {
    pub(crate) engine: Engine,
    pub(crate) provider: Box<dyn Provider>,
    /// The account's name in config.toml.
    pub(crate) account: String,
    pub(crate) request: Request,
    pub(crate) size: Option<Size>,
}

/// What a person agreed to, and what was settled before.
#[derive(Default)]
pub(crate) struct Agreed {
    pub(crate) settled: Vec<Settled>,
    /// Nothing for a program, which was not asked.
    seen: Option<Seen>,
}

/// What a person saw.
struct Seen {
    quote: GroupQuote,
    /// What was asked for, with the room that the account has for it.
    request: Request,
}

impl Kind {
    /// Reads the config and what is asked for. A mistake is said here, before anybody is asked and before
    /// anything is written. `then` is found out in between, because it can refuse too.
    pub(crate) fn opens<T>(
        &self,
        key: Option<&str>,
        size: Option<Size>,
        output: Output,
        then: impl FnOnce() -> Result<T, Refusal>,
    ) -> Result<(Renting, T), Refusal> {
        let home = Home::open()?;
        let config = commands::config(&home)?;
        opted_in(&config, output)?;
        let mut wanted = self.wanted(key);
        let (account, region) = wanted.place(&config).map_err(|wrong| wrong.refusal)?;
        // With a need the type is not known yet.
        if self.need.is_none() {
            wanted.request(&config).map_err(|wrong| wrong.refusal)?;
        }
        let login = &config.accounts[&account];
        // Before the first record, so that a provider that is not built yet leaves nothing behind.
        let provider = PROVIDERS.of(login, &home)?;
        let login_name = login.profile.clone();
        let then = then()?;
        let engine = Engine::open(PROVIDERS, home, config)?;
        wanted.from = self.source(&engine, output)?;
        let life = engine.life(&*provider);
        let servers = size.map_or(1, |size| size.count);
        let request = self.request(wanted, &life, (&login_name, &region, servers), output)?;
        let renting = Renting {
            engine,
            provider,
            account,
            request,
            size,
        };
        Ok((renting, then))
    }

    /// What is asked for, with the type that a need comes to.
    fn request(
        &self,
        mut wanted: Wanted,
        life: &Lifecycle<'_>,
        (profile, region, servers): (&str, &str, u32),
        output: Output,
    ) -> Result<Request, Refusal> {
        if let Some(need) = &self.need {
            let key = wanted.key.clone();
            let wish = Wish {
                need,
                profile,
                region,
                servers,
                capacity: wanted.capacity,
                key: key.as_deref(),
            };
            let its = cheapest(life, wish);
            let its = anyrig_actions::run(its)?;
            if !output.json {
                output.note(&its.says);
            }
            wanted.server_type = Some(its.server_type);
        }
        let request = wanted.request(life.config);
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

    fn wanted(&self, key: Option<&str>) -> Wanted {
        Wanted {
            account: self.account.clone(),
            server_type: self.server_type.clone(),
            region: self.region.clone(),
            capacity: self.capacity.capacity(),
            time: self.time,
            max_usd: self.max_usd,
            key: key.map(ToOwned::to_owned),
            name: self.name.clone(),
            description: self.description.clone(),
            project: self.project.clone(),
            labels: self.labels.clone(),
            size: None,
            from: None,
        }
    }
}

impl Renting {
    /// What a start would do now. It starts nothing.
    pub(crate) async fn plan(&self) -> Result<Rental, Refusal> {
        self.planned().await.map(|(_, plan)| plan)
    }

    async fn planned(&self) -> Result<(Seen, Rental), Refusal> {
        let life = self.engine.life(&*self.provider);
        let mut request = self.request.clone();
        let (quote, said) = beforehand::quote(&life, &mut request, self.size).await?;
        let plan = quote.clone();
        let plan = Rental::planned(plan, said, self.size, &self.account, &self.engine)?;
        Ok((Seen { quote, request }, plan))
    }

    /// Compares the records with what the providers say, shows a person what would start, and asks. `show` gets the
    /// plan, and `more` stands below it.
    pub(crate) async fn agree(
        &self,
        consent: Consent,
        output: Output,
        show: impl Fn(&str),
        more: &str,
    ) -> Result<Agreed, Refusal> {
        let settled = self
            .engine
            .look_first(self.engine.login(&self.account))
            .await?;
        if output.json {
            steps::reached("up.agreed");
            return Ok(Agreed {
                settled,
                seen: None,
            });
        }
        for one in &settled {
            output.note(&one.text());
        }
        let (seen, plan) = self.planned().await?;
        let quote = &seen.quote;
        show(&(plan.text() + more));
        if !quote.is_reused {
            let question = if quote.servers.len() == 1 {
                "Start it?"
            } else {
                "Start them?"
            };
            consent.ask(question, "nothing was started")?;
            // The answer may have taken a while, and it was about the file that was in force then.
            let now = commands::config(&self.engine.home)?.project;
            is_as_seen(now.as_ref(), self.engine.config.project.as_ref())?;
            output.note("starting. This can take a few minutes. Ctrl+C ends what was started");
        }
        steps::reached("up.agreed");
        Ok(Agreed {
            settled,
            seen: Some(seen),
        })
    }

    /// Starts what was agreed to.
    pub(crate) async fn start(
        &self,
        agreed_to: &Agreed,
        stop: &Stop,
        output: Output,
    ) -> Result<StartedGroup, Refusal> {
        let seen = agreed_to.seen.as_ref();
        let heard = Heard::of(seen.map_or(1, |seen| seen.quote.servers.len()));
        let say = |progress| {
            if !output.json {
                heard.hears(progress);
                output.note(&heard.says(progress));
            }
        };
        let life = Lifecycle {
            progress: &say,
            ..self.engine.life(&*self.provider)
        };
        match seen {
            Some(Seen { quote, request }) => {
                agreed(&life, request.clone(), self.size, quote, stop).await
            }
            None => unseen(&life, self.request.clone(), self.size, stop).await,
        }
    }
}

/// A program may only start a server where somebody has said so in the project itself. A person at a terminal
/// needs nobody's leave but their own config.
pub(crate) fn opted_in(config: &Config, output: Output) -> Result<(), Refusal> {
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

impl Answer for Rental {
    fn text(&self) -> String {
        if self.is_new_plan() {
            return facts(&self.plan());
        }
        let says = self.says();
        let lines = |all: Vec<(&str, String)>| -> String {
            let line = |(name, value): (&str, String)| format!("{name}: {value}\n");
            all.into_iter().map(line).collect()
        };
        match self.outcome() {
            Outcome::Planned => format!("{says}\n"),
            Outcome::Started => format!("\n{says}\n{}", lines(self.next())),
            Outcome::Reused => {
                let last = self.next().pop().into_iter().collect();
                format!("\n{says}\n{}", lines(last))
            }
        }
    }
}
