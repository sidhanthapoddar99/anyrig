//! What `anyrig up` and `anyrig run` share: the kind of server that is wanted, what it can cost, the question,
//! and the start.

use std::{
    io::{self, IsTerminal},
    path::Path,
};

use anyrig_actions::{
    ANY, Asking, Engine, Settled,
    choose::{Chosen, Wish, choose},
    given,
    kept::find::{of_project, to_start_from},
    project::is_as_seen,
    start::{self, Heard, Outcome, Rental, Seen, Wanted, look_at, unseen, usual_time},
    strangers::nobody_agreed,
};
use anyrig_base::{home::Home, steps};
use anyrig_catalog::{choosing::Allowed, need::Need};
use anyrig_config::Config;
use anyrig_lifecycle::{JobSends, Lifecycle, Request, Size, StartedAny, Stop};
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
    /// What it needs instead of a type: cpus=32,mem=64G. It takes the best machine that certainly has all of it, at
    /// the default account or, without one, at any. See it first: anyrig choose --need cpus=32,mem=64G
    #[arg(long, conflicts_with = "server_type")]
    need: Option<Need>,
    #[command(flatten)]
    place: Place,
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
    #[command(flatten)]
    start: StartFrom,
}

/// What a server starts from, for a choice alone and for a start.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct StartFrom {
    /// Start it from this snapshot, by its name or its ID, instead of a plain system. It runs only where that lies
    #[arg(long, value_name = "SNAPSHOT", value_parser = given::word, conflicts_with = "image")]
    from: Option<String>,
    /// Start it from the newest image of this name. The default is the image of the project's anyrig.toml
    #[arg(long, value_name = "IMAGE", value_parser = given::word)]
    image: Option<String>,
}

impl StartFrom {
    /// The snapshot or image that it means. A name that means none is refused, and never becomes a plain start.
    pub(crate) fn record(
        &self,
        engine: &Engine,
        output: Output,
    ) -> Result<Option<RecordId>, Refusal> {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum How {
    OnDemand,
    Spot,
    /// Whichever is cheaper now
    Any,
}

impl How {
    /// The one of the two that is meant. Nothing when both are.
    pub(crate) const fn only(self) -> Option<Capacity> {
        match self {
            Self::OnDemand => Some(Capacity::OnDemand),
            Self::Spot => Some(Capacity::Spot),
            Self::Any => None,
        }
    }

    /// The same for a choice.
    pub(crate) fn allowed(self) -> Allowed {
        start::How::from(self).allowed()
    }
}

impl From<How> for start::How {
    fn from(how: How) -> Self {
        match how {
            How::OnDemand => Self::OnDemand,
            How::Spot => Self::Spot,
            How::Any => Self::Any,
        }
    }
}

/// Where a job may run, for a choice alone and for a start.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Place {
    /// The account in config.toml that pays, or the word any for all of them. The default is defaults.account. With
    /// a need it is all of them when that is not set
    #[arg(long, value_name = "NAME", value_parser = given::word)]
    pub(crate) account: Option<String>,
    /// Where it runs, or the word any for every region that is on. The default is the region of each account
    #[arg(long, value_parser = given::word)]
    pub(crate) region: Option<String>,
    /// Look in the country of this region, or else in the nearest one
    #[arg(long, value_name = "REGION", value_parser = given::word, conflicts_with = "region")]
    pub(crate) near: Option<String>,
    /// How it may be paid for. A spot server is cheaper, and the provider may take it back at any time. With any it
    /// takes whichever is cheaper now, and when that spot server is gone by the start, the same one on demand if that
    /// is the best of those
    #[arg(long, value_enum, value_name = "HOW", default_value = "on-demand")]
    pub(crate) capacity: How,
    /// How much each server sends to the internet, such as 100G. The price of all of it is set aside from the start
    #[arg(long, value_name = "AMOUNT", value_parser = given::traffic)]
    pub(crate) traffic_out: Option<u64>,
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
    /// Which servers will do.
    pub(crate) how: start::How,
    pub(crate) size: Option<Size>,
    /// Why it should run there, when anyrig chose the place.
    pub(crate) chosen: Option<Chosen>,
    /// What was left open, when anyrig chose the place.
    pub(crate) wish: Option<Wish>,
    /// The person's own limit. The one of the request may be the price that was seen with the choice.
    pub(crate) limit: Option<Usd>,
    /// What was settled before the choice.
    settled: Vec<Settled>,
}

/// What a person agreed to, and what was settled before.
#[derive(Default)]
pub(crate) struct Agreed {
    pub(crate) settled: Vec<Settled>,
    /// Nothing for a program, which was not asked.
    seen: Option<Seen>,
}

impl Kind {
    /// Reads the config and what is asked for. A mistake is said here, before anybody is asked and before
    /// anything is written. `then` is found out in between, because it can refuse too.
    ///
    /// Where something is left open, the place is chosen here, over all accounts that are meant.
    pub(crate) fn opens(
        &self,
        key: Option<&str>,
        size: Option<Size>,
        output: Output,
        then: impl FnOnce() -> Result<Then, Refusal>,
    ) -> Result<(Renting, Then), Refusal> {
        self.opens_for_a_job(key, size, output, then, |_, _| Ok(None))
    }

    /// The same for a job. `sends` says what its saves can send from a server that runs this long, because that has a
    /// price of its own at each place.
    pub(crate) fn opens_for_a_job(
        &self,
        key: Option<&str>,
        size: Option<Size>,
        output: Output,
        then: impl FnOnce() -> Result<Then, Refusal>,
        sends: impl FnOnce(&Engine, SignedDuration) -> Result<Option<JobSends>, Refusal>,
    ) -> Result<(Renting, Then), Refusal> {
        let home = Home::open()?;
        let config = commands::config(&home)?;
        opted_in(&config, output)?;
        let mut wanted = self.wanted(key, size);
        if !self.is_open() {
            let (account, _) = wanted.request(&config).map_err(|wrong| wrong.refusal)?;
            // Before the first record, so that a provider that is not built yet leaves nothing behind.
            PROVIDERS.of(&config.accounts[&account], &home)?;
        }
        let then = then()?;
        let engine = Engine::open(PROVIDERS, home, config)?;
        wanted.from = self.start.record(&engine, output)?;
        let time = self.time.unwrap_or_else(|| usual_time(&engine.config));
        let sends = sends(&engine, time)?;
        let (mut chosen, mut wish, mut settled) = (None, None, Vec::new());
        // An image decides where it can run and what its disk costs, so nothing starts from one without the choice.
        if self.is_open() || wanted.from.is_some() {
            if then != Then::Show {
                settled = leftovers(&engine, output)?;
            }
            let mut open = self.wish(&wanted);
            open.sends = sends.iter().flat_map(|its| its.to.clone()).collect();
            let its = choose(&engine, PROVIDERS, &open)?;
            its.put_into(&mut wanted);
            (chosen, wish) = (Some(its), Some(open));
        }
        let (account, mut request) = wanted
            .request(&engine.config)
            .map_err(|wrong| wrong.refusal)?;
        request.sends = sends;
        let provider = PROVIDERS.of(&engine.config.accounts[&account], &engine.home)?;
        let renting = Renting {
            engine,
            provider,
            account,
            request,
            how: wanted.how,
            size,
            chosen,
            wish,
            limit: self.max_usd,
            settled,
        };
        Ok((renting, then))
    }

    /// Which servers will do, as the person said it.
    pub(crate) fn how(&self) -> start::How {
        self.place.capacity.into()
    }

    /// Whether something is left for anyrig to choose. With a type and a place nothing is.
    fn is_open(&self) -> bool {
        let place = &self.place;
        let is_any = |word: &Option<String>| word.as_deref() == Some(ANY);
        self.need.is_some()
            || is_any(&place.account)
            || is_any(&place.region)
            || place.near.is_some()
            || place.capacity == How::Any
    }

    fn wish(&self, wanted: &Wanted) -> Wish {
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
            sends: Vec::new(),
            among: None,
            but: Vec::new(),
            max_usd: self.max_usd,
            key: wanted.key.clone(),
            size: wanted.size,
            asking: Asking::WhenOld,
            from: wanted.from.clone(),
            more: wanted.options(),
        }
    }

    fn wanted(&self, key: Option<&str>, size: Option<Size>) -> Wanted {
        Wanted {
            account: self.place.account.clone(),
            server_type: self.server_type.clone(),
            region: self.place.region.clone(),
            // Where either will do, the choice says which one it is.
            how: self.place.capacity.into(),
            time: self.time,
            traffic_out_gib: self.place.traffic_out,
            max_usd: self.max_usd,
            key: key.map(ToOwned::to_owned),
            name: self.name.clone(),
            description: self.description.clone(),
            project: self.project.clone(),
            labels: self.labels.clone(),
            size,
            from: None,
        }
    }
}

impl Renting {
    /// Asks before the folder goes to a stranger's machine. It comes before anything is started, because a server that
    /// may not get its files costs money for nothing.
    pub(crate) fn may_take(&self, folder: &Path, consent: Consent) -> Result<(), Refusal> {
        let engine = &self.engine;
        let login = engine.login(&self.account);
        let Some(question) = engine.before_copy(login, folder)? else {
            return Ok(());
        };
        let otherwise = "nothing was started";
        if consent == Consent::Given {
            let by_hand = "the same command in a terminal, without --yes and --json";
            return Err(nobody_agreed(otherwise, by_hand));
        }
        consent.ask(&question.text, otherwise)?;
        engine.agreed(&question)
    }

    /// What a start would do now. It starts nothing.
    pub(crate) async fn plan(&self) -> Result<Rental, Refusal> {
        self.planned().await.map(|(_, plan)| plan)
    }

    async fn planned(&self) -> Result<(Seen, Rental), Refusal> {
        let life = self.engine.life(&*self.provider);
        let seen = look_at(&life, &self.request, self.size, self.how).await;
        let seen = seen.map_err(|why| self.failed(why))?;
        let plan = seen.plan(&self.account, &self.engine)?;
        Ok((seen, plan.because(self.chosen.as_ref())))
    }

    /// The same refusal with what helps: the next best place, or whose money a cap still holds.
    fn failed(&self, why: Refusal) -> Refusal {
        match &self.chosen {
            Some(chosen) => chosen.failed(&self.engine, why, self.limit),
            None => self.engine.with_leftovers(why),
        }
    }

    /// The answer once it runs.
    pub(crate) fn done(&self, started: StartedAny, agreed: Agreed) -> Result<Rental, Refusal> {
        let StartedAny { started, fell_back } = started;
        let its = Rental::done(
            started,
            self.size,
            &self.account,
            agreed.settled,
            &self.engine,
        )?;
        Ok(its.because(self.chosen.as_ref()).fell_back(fell_back))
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
        let looked = self
            .engine
            .look_first(self.engine.login(&self.account))
            .await?;
        let shown = self.settled.len();
        let settled: Vec<_> = self.settled.iter().cloned().chain(looked).collect();
        if output.json {
            steps::reached("up.agreed");
            return Ok(Agreed {
                settled,
                seen: None,
            });
        }
        for one in &settled[shown..] {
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
    ) -> Result<StartedAny, Refusal> {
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
        let started = match seen {
            Some(seen) => seen.start(&life, stop).await,
            None => unseen(&life, &self.request, self.size, self.how, stop).await,
        };
        let started = started.map_err(|why| self.failed(why))?;
        let its = &started.started;
        if let Some(chosen) = &self.chosen
            && let Some(note) = chosen.keep(&self.engine, &its.servers, its.is_reused)
            && !output.json
        {
            output.note(&note);
        }
        Ok(started)
    }
}

/// Money is still set aside for what an earlier program left halfway, so that is settled before anything is held
/// against the caps.
fn leftovers(engine: &Engine, output: Output) -> Result<Vec<Settled>, Refusal> {
    let open = engine.still_open()?;
    if !open.iter().any(|one| one.is_left(&engine.home)) {
        return Ok(Vec::new());
    }
    let settled = anyrig_actions::run(engine.settle(&[]))?;
    if !output.json {
        for one in &settled {
            output.note(&one.text());
        }
    }
    Ok(settled)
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
