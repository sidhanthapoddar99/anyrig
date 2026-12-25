//! `anyrig up`: what it would start and what that can cost, the question, and the start itself.

use std::{collections::BTreeMap, sync::Arc};

use anyrig_base::{home::Home, random, steps};
use anyrig_config::{Account, Config};
use anyrig_lifecycle::{Lifecycle, Progress, Quote, Request, Started, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::Capacity,
    words::{Times, clean, cost, price, span},
};
use clap::ValueEnum;
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    ask::Consent,
    engine::{self, CapLeft, Engine, Settled, caps},
    find, given,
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

/// A server that a start gave, or would give.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct Rented {
    pub(crate) outcome: Outcome,
    /// anyrig's own ID of the server. A plan has none, unless the request key has a server already.
    pub(crate) id: Option<RecordId>,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) project: Option<String>,
    pub(crate) labels: BTreeMap<String, String>,
    pub(crate) provider: String,
    /// The account's name in the config.
    pub(crate) account: String,
    pub(crate) region: String,
    pub(crate) server_type: String,
    pub(crate) capacity: Capacity,
    pub(crate) price_per_hour: Usd,
    /// When it ends by itself, as the server or its provider was read back to hold. Nothing for a plan.
    #[schemars(with = "Option<String>")]
    pub(crate) proved_end: Option<Timestamp>,
    /// The end that it was or would be asked for with. Money is set aside until then.
    #[schemars(with = "String")]
    pub(crate) reserved_end: Timestamp,
    /// The most it can cost until that end. Nothing when it cannot be told.
    pub(crate) most_it_can_cost: Option<Usd>,
    /// What is left of each cap that covers it, with its money set aside. Empty when nothing new starts.
    pub(crate) caps: Vec<CapLeft>,
    /// The other open servers with the same name, so that only an ID tells them apart.
    pub(crate) same_name: Vec<RecordId>,
    /// What earlier programs had left halfway. A plan settles nothing.
    pub(crate) settled: Vec<Settled>,
    /// The computer that asked for it.
    pub(crate) requester: NodeId,
    #[serde(skip)]
    view: View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Outcome {
    /// Nothing was started. With an ID, the request key has this server already, and asking for it gives it
    /// back when it still runs.
    Planned,
    /// It was started, ssh works on it, and it proved that it ends by itself.
    Started,
    /// The request key had this server already, and it still runs. Nothing was started.
    Reused,
}

/// What only a person's text needs.
#[derive(Debug)]
struct View {
    times: Times,
    now: Timestamp,
}

pub(crate) fn run(up: &Up, output: Output) -> Result<(), Refusal> {
    let home = Home::open()?;
    let config = Config::read(&home.config(), anyrig_providers::NAMES)?;
    let (account, request) = up.request(&config)?;
    let login = &config.accounts[&account];
    // Before the first record, so that a provider that is not built yet leaves nothing behind.
    let provider = anyrig_providers::open(&login.provider, &login.profile, home.root())?;
    let consent = match up.dry_run {
        true => None,
        false => Some(Consent::of(up.yes, output)?),
    };
    let engine = Engine::open(home, config)?;
    let say = |progress| {
        if !output.json {
            output.note(match progress {
                Progress::Made => "the server is made. Waiting until ssh works on it",
                Progress::Answered => {
                    "ssh works. Asking the server to prove that it ends by itself"
                }
            });
        }
    };
    let life = Lifecycle {
        progress: &say,
        ..engine.life(&*provider)
    };
    engine::run(async {
        let Some(consent) = consent else {
            let quote = life.quote(&request).await?;
            output.answer(&Rented::planned(quote, account, &engine)?)?;
            if !output.json {
                output.note("this was a dry run, so nothing was started");
            }
            return Ok(());
        };
        let settled = engine.settle().await?;
        let mut request = request;
        let mut is_reuse = false;
        if !output.json {
            for one in &settled {
                output.note(&one.text());
            }
            let quote = life.quote(&request).await?;
            request.max_usd = agreed(&quote);
            is_reuse = quote.is_reused;
            output.print(&Rented::planned(quote, account.clone(), &engine)?.text());
            if !is_reuse {
                consent.ask("Start it?", "nothing was started")?;
                output.note("starting. This can take a few minutes. Ctrl+C ends what was started");
            }
        }
        steps::reached("up.agreed");
        let stop = Arc::new(Stop::default());
        let told = stop.clone();
        signals::watch(output, move || interrupted(&told, output))?;
        let started = life.start_until(&request, &stop).await;
        let started = started.map_err(|why| if is_reuse { ended_meanwhile(why) } else { why })?;
        output.answer(&Rented::done(started, account, settled, &engine)?)
    })
}

/// The most that the start may cost now. A price that rose since the person saw it is refused, and where they
/// saw that nothing new starts, nothing may.
fn agreed(quote: &Quote) -> Option<Usd> {
    if quote.is_reused {
        Some(Usd::ZERO)
    } else {
        quote.most
    }
}

/// The person saw that the key has a server, and it ended before the start looked for it.
fn ended_meanwhile(why: Refusal) -> Refusal {
    if why.cause != Cause::CapReached {
        return why;
    }
    Refusal::new(
        Cause::NotFound,
        "The server with this request key has just ended, and nothing was started",
        "Ask again to see what a new one costs",
    )
}

/// The first time, the start ends what it has started. The second time, the program ends where it stands.
fn interrupted(stop: &Stop, output: Output) -> Option<Refusal> {
    if stop.ask() {
        if !output.json {
            output.note(
                "stopping. What was started is ended first. Press Ctrl+C again to stop at once",
            );
        }
        return None;
    }
    Some(match stop.server() {
        None => Refusal::new(
            Cause::Stopped,
            "It was stopped at once, before anything was started",
            "Ask again when you need the server",
        ),
        Some(id) => Refusal::new(
            Cause::Stopped,
            format!("It was stopped at once, so server {id} may still run and cost money"),
            format!("anyrig settles it before its next start. To end it now: anyrig down {id}"),
        ),
    })
}

impl Up {
    /// The account's name, and what is asked for. What was left out comes from the config, and what stands
    /// nowhere is refused with the way to give it.
    fn request(&self, config: &Config) -> Result<(String, Request), Refusal> {
        let (name, account) = self.account(config)?;
        let server_type = self.server_type.clone().ok_or_else(|| {
            missing(
                "No type of server was given",
                "Give the provider's own word for it, such as --type t3.small",
            )
        })?;
        let region = self.region.clone().or_else(|| account.region.clone());
        let region = region.ok_or_else(|| {
            missing(
                &format!("No region was given, and account {name} has none"),
                &format!("Give one with --region, or set accounts.{name}.region in config.toml"),
            )
        })?;
        let hours = SignedDuration::from_hours(config.defaults.hours.into());
        let request = Request {
            name: match &self.name {
                Some(name) => name.clone(),
                None => made_up(&server_type)?,
            },
            description: self.description.clone().unwrap_or_default(),
            project: self.project.clone(),
            labels: given::labels(&self.labels)?,
            profile: account.profile.clone(),
            server_type,
            region,
            capacity: match self.capacity {
                How::OnDemand => Capacity::OnDemand,
                How::Spot => Capacity::Spot,
            },
            time: self.time.unwrap_or(hours),
            max_usd: self.max_usd,
            key: self.key.clone(),
        };
        Ok((name, request))
    }

    fn account<'c>(&self, config: &'c Config) -> Result<(String, &'c Account), Refusal> {
        let write = "a table [accounts.<name>] with provider, profile and region";
        let Some(name) = self.account.as_ref().or(config.defaults.account.as_ref()) else {
            return Err(missing(
                "No account was given, and config.toml has no default one",
                &if config.accounts.is_empty() {
                    format!("Write {write} into config.toml. See how: anyrig up --help")
                } else {
                    "Give one with --account, or set defaults.account in config.toml".to_owned()
                },
            ));
        };
        let account = config.accounts.get(name).ok_or_else(|| {
            let names: Vec<_> = config.accounts.keys().map(String::as_str).collect();
            missing(
                &format!("config.toml has no account called {name}"),
                &if names.is_empty() {
                    format!("Write {write} into it. See how: anyrig up --help")
                } else {
                    format!("Use one of: {}", names.join(", "))
                },
            )
        })?;
        Ok((name.clone(), account))
    }
}

fn missing(what: &str, fix: &str) -> Refusal {
    Refusal::new(Cause::Usage, what, fix)
}

/// Such as "t3.small-k7qm". Random letters, because two programs may start at the same moment.
fn made_up(server_type: &str) -> Result<String, Refusal> {
    const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let letters = random::bytes::<4>()?.map(|byte| char::from(LETTERS[usize::from(byte % 32)]));
    Ok(format!("{server_type}-{}", String::from_iter(letters)))
}

impl Rented {
    fn planned(quote: Quote, account: String, engine: &Engine) -> Result<Self, Refusal> {
        let id = quote.is_reused.then(|| quote.record.id.clone());
        Ok(Self {
            id,
            proved_end: None,
            most_it_can_cost: quote.most,
            caps: quote.rooms.into_iter().map(CapLeft::from).collect(),
            ..Self::of(quote.record, account, engine)?
        })
    }

    fn done(
        started: Started,
        account: String,
        settled: Vec<Settled>,
        engine: &Engine,
    ) -> Result<Self, Refusal> {
        let outcome = if started.is_reused {
            Outcome::Reused
        } else {
            Outcome::Started
        };
        Ok(Self {
            outcome,
            most_it_can_cost: started.most,
            caps: started.rooms.into_iter().map(CapLeft::from).collect(),
            settled,
            ..Self::of(started.record, account, engine)?
        })
    }

    fn of(record: Record, account: String, engine: &Engine) -> Result<Self, Refusal> {
        let Body::Server(server) = record.body else {
            let what = format!("Record {} is no server", record.id);
            return Err(Refusal::internal(what));
        };
        let mut same_name = find::open_with_name(engine, &record.name)?;
        same_name.retain(|id| *id != record.id);
        Ok(Self {
            outcome: Outcome::Planned,
            same_name,
            id: Some(record.id),
            name: record.name,
            description: record.description,
            project: record.project,
            labels: record.labels,
            provider: record.account.provider,
            account,
            region: server.region,
            server_type: server.server_type,
            capacity: server.capacity,
            price_per_hour: server.price_per_hour,
            proved_end: server.proved_end,
            reserved_end: server.reserved_end,
            most_it_can_cost: None,
            caps: Vec::new(),
            settled: Vec::new(),
            requester: record.requester,
            view: View {
                times: engine.times(),
                now: engine.now(),
            },
        })
    }

    /// Such as "Fri 25 Dec 2026, 16:30, in 2h 00m".
    fn when(&self, end: Timestamp) -> String {
        let left = span(end.duration_since(self.view.now));
        format!("{}, in {left}", self.view.times.whole(end))
    }

    fn plan(&self) -> String {
        let how = match self.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "spot, so the provider may take it back at any time",
        };
        let mut lines = vec![("Server", self.name.clone())];
        if !self.description.is_empty() {
            lines.push(("What for", self.description.clone()));
        }
        lines.extend([
            ("Type", format!("{}, {how}", self.server_type)),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
            ("Price", price(self.price_per_hour)),
            ("Ends by itself", self.when(self.reserved_end)),
        ]);
        let most = self.most_it_can_cost;
        let most = most.map_or_else(|| "not known".to_owned(), cost);
        lines.push(("Most it can cost", most));
        lines.extend(caps(&self.caps));
        if !self.same_name.is_empty() {
            let ids: Vec<_> = self.same_name.iter().map(RecordId::as_str).collect();
            let has = if ids.len() == 1 {
                "an open server has this name already"
            } else {
                "open servers have this name already"
            };
            let what = format!("{has}, so use IDs to tell them apart: {}", ids.join(", "));
            lines.push(("Same name", what));
        }
        facts(&lines)
    }
}

impl Answer for Rented {
    fn text(&self) -> String {
        let id = self.id.as_ref().map(RecordId::as_str).unwrap_or_default();
        let name = clean(&self.name);
        let end = self.proved_end.unwrap_or(self.reserved_end);
        match self.outcome {
            Outcome::Planned if self.id.is_none() => self.plan(),
            Outcome::Planned => format!(
                "This request key has a server already: {name}, {id}. It is given back when it still runs, and \
                 nothing new starts.\n"
            ),
            Outcome::Started => format!(
                "\n{name} was started. It proved that it ends by itself: {}.\nIts ID is {id}.\nOpen a shell on \
                 it: anyrig ssh {id}\nEnd it sooner: anyrig down {id}\n",
                self.when(end)
            ),
            Outcome::Reused => format!(
                "\n{name} still runs, and nothing new was started. It proved that it ends by itself: {}.\nEnd it \
                 sooner: anyrig down {id}\n",
                self.when(end)
            ),
        }
    }
}
