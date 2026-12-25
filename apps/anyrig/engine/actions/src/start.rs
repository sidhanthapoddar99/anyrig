//! A start: what is asked for, what that would do and cost, and what came of it.

use std::collections::BTreeMap;

use anyrig_base::random;
use anyrig_config::{Account, Config};
use anyrig_lifecycle::{Lifecycle, Progress, Quote, Request, Started, Stop};
use anyrig_provider_contract::Offer;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::{Body, Record},
    server::Capacity,
    words::{clean, cost, plain, price},
};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    CapLeft, Engine, Settled,
    choose::{Chosen, quoted},
    engine::View,
    find,
    form::{Field, Wrong},
    given, project,
    room::{Line, Say, caps},
};

/// Said to whoever stops a start, before what was started is ended.
pub const STOPPING: &str =
    "stopping. What was started is ended first. Press Ctrl+C again to stop at once";

/// What is asked for, as far as somebody said it. What was left out comes from the config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub account: Option<String>,
    pub server_type: Option<String>,
    pub region: Option<String>,
    pub capacity: Capacity,
    pub time: Option<SignedDuration>,
    /// How much it sends to the internet, so that money is set aside for that too.
    pub traffic_out_gib: Option<u64>,
    /// Refuse when it could cost more than this until its end.
    pub max_usd: Option<Usd>,
    pub key: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub project: Option<String>,
    pub labels: Vec<(String, String)>,
}

/// A server that a start gave, or would give.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Rented {
    pub outcome: Outcome,
    /// anyrig's own ID of the server. A plan has none, unless the request key has a server already.
    pub id: Option<RecordId>,
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    /// The project file that was in force.
    pub project_file: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub provider: String,
    /// The account's name in the config.
    pub account: String,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub price_per_hour: Usd,
    /// When it ends by itself, as the server or its provider was read back to hold. Nothing for a plan.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    /// The end that it was or would be asked for with. Money is set aside until then.
    #[schemars(with = "String")]
    pub reserved_end: Timestamp,
    /// The most it can cost until that end. Nothing when it cannot be told.
    pub most_it_can_cost: Option<Usd>,
    /// What an hour still costs after its own end, until anyrig deletes it. It is not in the most that it can
    /// cost. Nothing for a server that was there already.
    pub after_end_per_hour: Option<Usd>,
    /// What the provider says of a stranger's machine. Nothing for a server that was there already.
    pub host: Option<String>,
    /// What is left of each cap that covers it, with its money set aside. Empty when nothing new starts.
    pub caps: Vec<CapLeft>,
    /// The other open servers with the same name, so that only an ID tells them apart.
    pub same_name: Vec<RecordId>,
    /// What earlier programs had left halfway. A plan settles nothing.
    pub settled: Vec<Settled>,
    /// Why it runs there, when anyrig chose the place. Nothing when a person named everything.
    pub chosen: Option<Chosen>,
    /// The computer that asked for it.
    pub requester: NodeId,
    #[serde(skip)]
    view: View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Nothing was started. With an ID, the request key has this server already, and asking for it gives it
    /// back when it still runs.
    Planned,
    /// It was started, ssh works on it, and it proved that it ends by itself.
    Started,
    /// The request key had this server already, and it still runs. Nothing was started.
    Reused,
}

/// How far a start is, for a person who waits.
pub const fn says(progress: Progress) -> &'static str {
    match progress {
        Progress::Made => "the server is made. Waiting until ssh works on it",
        Progress::Answered => "ssh works. Asking the server to prove that it ends by itself",
    }
}

/// The start that a person agreed to when they saw this quote. A price that rose since then is refused, and
/// where they saw that nothing new starts, nothing may.
pub async fn agreed(
    life: &Lifecycle<'_>,
    mut request: Request,
    quote: &Quote,
    stop: &Stop,
) -> Result<Started, Refusal> {
    request.max_usd = if quote.is_reused {
        Some(Usd::ZERO)
    } else {
        quote.most
    };
    let started = life.start_until(&request, stop).await;
    started.map_err(|why| {
        if quote.is_reused {
            ended_meanwhile(why)
        } else {
            why
        }
    })
}

/// The person saw that the key has a server, and it ended before the start looked for it.
pub(crate) fn ended_meanwhile(why: Refusal) -> Refusal {
    if why.cause != Cause::CapReached {
        return why;
    }
    Refusal::new(
        Cause::NotFound,
        "The server with this request key has just ended, and nothing was started",
        "Ask again to see what a new one costs",
    )
}

/// What is true of a start that is cut off where it stands, instead of being told to stop.
pub fn cut_off(server: Option<&RecordId>) -> Refusal {
    match server {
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
    }
}

impl Wanted {
    /// The account's name, and what is asked for. What was left out comes from the config, and what stands
    /// nowhere is refused with the way to give it.
    pub fn request(&self, config: &Config) -> Result<(String, Request), Wrong> {
        let (name, region) = self.place(config)?;
        let account = &config.accounts[&name];
        let server_type = self.server_type.clone().ok_or_else(|| {
            Wrong::at(
                Field::ServerType,
                "No type of server was given",
                "Give the provider's own word for it, such as --type t3.small, or what it needs, such as \
                 --need cpus=8,mem=32G",
            )
        })?;
        let labels = given::labels(&self.labels).map_err(|refusal| Wrong {
            field: Some(Field::Labels),
            refusal,
        })?;
        let request = Request {
            name: match &self.name {
                Some(name) => name.clone(),
                None => made_up(&server_type)?,
            },
            description: self.description.clone().unwrap_or_default(),
            project: project::name(config, self.project.as_ref())?,
            labels: project::labels(config, labels)?,
            profile: account.profile.clone(),
            server_type,
            region,
            capacity: self.capacity,
            time: self.time.unwrap_or_else(|| usual_time(config)),
            traffic_out_gib: self.traffic_out_gib,
            max_usd: self.max_usd,
            key: self.key.clone(),
        };
        Ok((name, request))
    }

    /// What it is called and found by, as options for a command that a person copies.
    pub fn options(&self) -> String {
        let one = |option: &str, value: &Option<String>| {
            let value = value.as_ref();
            value.map(|its| format!(" --{option} {}", quoted(its)))
        };
        let words = [
            one("key", &self.key),
            one("name", &self.name),
            one("description", &self.description),
            one("project", &self.project),
        ];
        let labels = self.labels.iter();
        let labels = labels.map(|(name, value)| {
            let label = format!("{name}={value}");
            format!(" --label {}", quoted(&label))
        });
        words.into_iter().flatten().chain(labels).collect()
    }

    /// The name of the account that pays, and the region where it runs.
    pub fn place(&self, config: &Config) -> Result<(String, String), Wrong> {
        let (name, account) = self.account(config)?;
        project::may_pay(config, &name, account)?;
        let region = project::region(config, self.region.as_ref(), account)?;
        let region = region.ok_or_else(|| {
            Wrong::at(
                Field::Region,
                format!("No region was given, and account {name} has none"),
                format!("Give one with --region, or set accounts.{name}.region in config.toml"),
            )
        })?;
        Ok((name, region))
    }

    fn account<'c>(&self, config: &'c Config) -> Result<(String, &'c Account), Wrong> {
        let write = "a table [accounts.<name>] with provider, profile and region";
        let missing = |what: String, fix: String| Wrong::at(Field::Account, what, fix);
        let Some(name) = self.account.as_ref().or(config.defaults.account.as_ref()) else {
            return Err(missing(
                "No account was given, and config.toml has no default one".to_owned(),
                if config.accounts.is_empty() {
                    format!("Write {write} into config.toml. See how: anyrig up --help")
                } else {
                    "Give one with --account, or set defaults.account in config.toml".to_owned()
                },
            ));
        };
        let account = config.accounts.get(name).ok_or_else(|| {
            let names: Vec<_> = config.accounts.keys().map(String::as_str).collect();
            missing(
                format!("config.toml has no account called {name}"),
                if names.is_empty() {
                    format!("Write {write} into it. See how: anyrig up --help")
                } else {
                    format!("Use one of: {}", names.join(", "))
                },
            )
        })?;
        Ok((name.clone(), account))
    }
}

/// How long a server runs when nobody says. A project can only make it shorter.
pub(crate) fn usual_time(config: &Config) -> SignedDuration {
    let hours = config.project.as_ref().and_then(|project| project.hours);
    let hours = hours.map_or(config.defaults.hours, |most| {
        most.min(config.defaults.hours)
    });
    SignedDuration::from_hours(hours.into())
}

/// Such as "t3.small-k7qm". Random letters, because two programs may start at the same moment.
fn made_up(server_type: &str) -> Result<String, Refusal> {
    const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let letters = random::bytes::<4>()?.map(|byte| char::from(LETTERS[usize::from(byte % 32)]));
    Ok(format!("{server_type}-{}", String::from_iter(letters)))
}

impl Rented {
    pub fn planned(quote: Quote, account: String, engine: &Engine) -> Result<Self, Refusal> {
        let id = quote.is_reused.then(|| quote.record.id.clone());
        Ok(Self {
            id,
            proved_end: None,
            most_it_can_cost: quote.most,
            caps: quote.rooms.into_iter().map(CapLeft::from).collect(),
            ..Self::of(quote.record, account, engine)?.with(quote.offer)
        })
    }

    pub fn done(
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
            ..Self::of(started.record, account, engine)?.with(started.offer)
        })
    }

    /// The same with what its provider says of it beside the price.
    fn with(self, offer: Option<Offer>) -> Self {
        let more = offer.map(|offer| offer.more).unwrap_or_default();
        Self {
            after_end_per_hour: more.after_end_per_hour,
            host: more.host.as_deref().map(plain),
            ..self
        }
    }

    /// The same with the reason for its place, when anyrig chose it.
    pub fn because(self, chosen: Option<&Chosen>) -> Self {
        Self {
            chosen: chosen.cloned(),
            ..self
        }
    }

    /// The reason as a line of its own, or nothing.
    pub fn why(&self) -> String {
        let reason = self.chosen.as_ref().map(|its| format!("{}\n", its.reason));
        reason.unwrap_or_default()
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
            project_file: engine.config.project.as_ref().map(|its| its.file.clone()),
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
            after_end_per_hour: None,
            host: None,
            caps: Vec::new(),
            settled: Vec::new(),
            chosen: None,
            requester: record.requester,
            view: engine.view(),
        })
    }

    /// Whether it says what a start would do, and nothing has a server yet.
    pub fn is_new_plan(&self) -> bool {
        self.outcome == Outcome::Planned && self.id.is_none()
    }

    /// Everything about a plan, for a person who has to agree to it.
    pub fn plan(&self) -> Vec<Line> {
        self.all(CapLeft::text)
    }

    pub(crate) fn all(&self, say: Say) -> Vec<Line> {
        let how = match self.capacity {
            Capacity::OnDemand => "on demand",
            Capacity::Spot => "spot, so the provider may take it back at any time",
        };
        let chosen = self.chosen.as_ref();
        let mut lines: Vec<_> = chosen
            .map(|its| ("Why there", its.reason.clone()))
            .into_iter()
            .collect();
        lines.push(("Server", self.name.clone()));
        if !self.description.is_empty() {
            lines.push(("What for", self.description.clone()));
        }
        lines.extend([
            ("Type", format!("{}, {how}", self.server_type)),
            ("Where", format!("{} at {}", self.region, self.provider)),
            ("Account", self.account.clone()),
        ]);
        lines.extend(self.host.iter().map(|host| ("Whose machine", host.clone())));
        lines.extend(self.after_end_per_hour.map(|after| {
            let after = price(after);
            ("After its end", format!("{after} until anyrig deletes it"))
        }));
        lines.extend(self.project.iter().map(|name| ("Project", name.clone())));
        if !self.labels.is_empty() {
            let labels = self.labels.iter();
            let labels: Vec<_> = labels
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            lines.push(("Labels", labels.join(", ")));
        }
        lines.extend(
            self.project_file
                .iter()
                .map(|file| ("Project file", file.clone())),
        );
        lines.extend(self.numbers(say));
        if let Some(what) = self.same_name() {
            lines.push(("Same name", what));
        }
        lines
    }

    /// What a start costs, when it ends and what is left then. They are the same lines for every start under
    /// the same caps, so a form can keep their places free.
    pub(crate) fn numbers(&self, say: Say) -> Vec<Line> {
        let most = self.most_it_can_cost;
        let mut lines = vec![
            ("Price", price(self.price_per_hour)),
            ("Ends by itself", self.view.when(self.reserved_end)),
            (
                "Most it can cost",
                most.map_or_else(|| "not known".to_owned(), cost),
            ),
        ];
        lines.extend(caps(&self.caps, say));
        lines
    }

    /// What to know when other open servers have its name.
    pub fn same_name(&self) -> Option<String> {
        if self.same_name.is_empty() {
            return None;
        }
        let ids: Vec<_> = self.same_name.iter().map(RecordId::as_str).collect();
        let has = if ids.len() == 1 {
            "an open server has this name already"
        } else {
            "open servers have this name already"
        };
        Some(format!(
            "{has}, so use IDs to tell them apart: {}",
            ids.join(", ")
        ))
    }

    fn its_id(&self) -> &str {
        self.id.as_ref().map(RecordId::as_str).unwrap_or_default()
    }

    /// What came of it, in one or two sentences.
    pub fn says(&self) -> String {
        let (id, name) = (self.its_id(), clean(&self.name));
        let end = self.view.when(self.proved_end.unwrap_or(self.reserved_end));
        match self.outcome {
            Outcome::Planned => format!(
                "This request key has a server already: {name}, {id}. It is given back when it still runs, and \
                 nothing new starts."
            ),
            Outcome::Started => {
                format!("{name} was started. It proved that it ends by itself: {end}.")
            }
            Outcome::Reused => format!(
                "{name} still runs, and nothing new was started. It proved that it ends by itself: {end}."
            ),
        }
    }

    /// How to go on with the server that it gave.
    pub fn next(&self) -> Vec<Line> {
        let id = self.its_id();
        vec![
            ("ID", id.to_owned()),
            ("Open a shell on it", format!("anyrig ssh {id}")),
            ("End it sooner", format!("anyrig down {id}")),
        ]
    }
}
