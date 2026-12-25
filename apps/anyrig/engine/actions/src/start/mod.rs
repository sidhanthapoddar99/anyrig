//! A start: what is asked for, what that would do and cost, and what came of it.

mod one;
mod rental;
mod several;

use std::sync::atomic::{AtomicU32, Ordering};

use anyrig_base::random;
use anyrig_config::{Account, Config};
use anyrig_lifecycle::{GroupQuote, Lifecycle, Progress, Request, Size, StartedGroup, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    server::Capacity,
    words::count,
};
use jiff::SignedDuration;

pub use one::{Outcome, Rented};
pub use rental::Rental;
pub use several::{Missing, RentedGroup};

use crate::{
    beforehand,
    choose::quoted,
    form::{Field, Wrong},
    given,
    own::is_no_account,
    project,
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
    /// How much each server sends to the internet, so that money is set aside for that too.
    pub traffic_out_gib: Option<u64>,
    /// Refuse when it could cost more than this until its end.
    pub max_usd: Option<Usd>,
    pub key: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub project: Option<String>,
    pub labels: Vec<(String, String)>,
    /// Several of them together. Nothing for one server alone.
    pub size: Option<Size>,
    /// The image or snapshot that it starts from.
    pub from: Option<RecordId>,
}

/// How far a start is, for a person who waits.
#[derive(Debug)]
pub struct Heard {
    servers: u32,
    made: AtomicU32,
    answered: AtomicU32,
}

impl Heard {
    /// Of the start of this many servers.
    pub fn of(servers: usize) -> Self {
        Self {
            servers: u32::try_from(servers).unwrap_or(u32::MAX),
            made: AtomicU32::new(0),
            answered: AtomicU32::new(0),
        }
    }

    /// One more of them has come this far. True when it was the last one.
    pub fn hears(&self, progress: Progress) -> bool {
        self.counter(progress).fetch_add(1, Ordering::Relaxed) + 1 == self.servers
    }

    pub fn says(&self, progress: Progress) -> String {
        if self.servers == 1 {
            let says = match progress {
                Progress::Made => "the server is made. Waiting until it answers",
                Progress::Answered => {
                    "it answers. Asking the server to prove that it ends by itself"
                }
            };
            return says.to_owned();
        }
        let (some, all) = (self.counter(progress).load(Ordering::Relaxed), self.servers);
        match progress {
            Progress::Made => {
                format!("{some} of {all} servers are made. Waiting until they answer")
            }
            Progress::Answered => {
                format!(
                    "{some} of {all} servers answer. Asking each to prove that it ends by itself"
                )
            }
        }
    }

    const fn counter(&self, progress: Progress) -> &AtomicU32 {
        match progress {
            Progress::Made => &self.made,
            Progress::Answered => &self.answered,
        }
    }
}

/// The start that a person agreed to when they saw this quote. A price that rose since then is refused, and
/// where they saw that nothing new starts, nothing may.
pub async fn agreed(
    life: &Lifecycle<'_>,
    mut request: Request,
    size: Option<Size>,
    quote: &GroupQuote,
    stop: &Stop,
) -> Result<StartedGroup, Refusal> {
    request.max_usd = if quote.is_reused {
        Some(Usd::ZERO)
    } else {
        // Their own limit still holds.
        [quote.most, request.max_usd].into_iter().flatten().min()
    };
    let started = life.start_group(&request, size, stop).await;
    started.map_err(|why| {
        if quote.is_reused {
            ended_meanwhile(why)
        } else {
            why
        }
    })
}

/// A start that nobody looked at first, as a program asks for one. What has no room under a quota is refused before
/// the provider is asked for a server.
pub async fn unseen(
    life: &Lifecycle<'_>,
    mut request: Request,
    size: Option<Size>,
    stop: &Stop,
) -> Result<StartedGroup, Refusal> {
    beforehand::quote(life, &mut request, size).await?;
    life.start_group(&request, size, stop).await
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
pub fn cut_off(servers: &[RecordId]) -> Refusal {
    match servers {
        [] => Refusal::new(
            Cause::Stopped,
            "It was stopped at once, before anything was started",
            "Ask again when you need the server",
        ),
        [id] => Refusal::new(
            Cause::Stopped,
            format!("It was stopped at once, so server {id} may still run and cost money"),
            format!("anyrig settles it before its next start. To end it now: anyrig down {id}"),
        ),
        [first, ..] => {
            let all: Vec<_> = servers.iter().map(RecordId::as_str).collect();
            Refusal::new(
                Cause::Stopped,
                format!(
                    "It was stopped at once, so {} may still run and cost money: {}",
                    count(all.len(), "server"),
                    all.join(", ")
                ),
                format!(
                    "anyrig settles those that are not ready before its next start. To end one now: anyrig down \
                     {first}"
                ),
            )
        }
    }
}

/// How many servers a person or a program asked for. Nothing for one alone.
pub fn size(count: Option<u32>, at_least: Option<u32>) -> Result<Option<Size>, Wrong> {
    let Some(count) = count else {
        return match at_least {
            None => Ok(None),
            Some(_) => Err(Wrong::at(
                Field::AtLeast,
                "It is not said how many servers to start",
                "Say how many, and then how many of them will do",
            )),
        };
    };
    let size = Size {
        count,
        at_least: at_least.unwrap_or(count),
    };
    let is_the_count = !(1..=Size::MOST).contains(&count);
    size.check().map_err(|refusal| Wrong {
        field: Some(if is_the_count {
            Field::Count
        } else {
            Field::AtLeast
        }),
        refusal,
    })?;
    Ok(Some(size))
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
            job: None,
            room: None,
            from: self.from.clone(),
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
        let size = self.size.map(|size| {
            let least = Some(size.at_least).filter(|least| *least != size.count);
            let least = least.map(|least| format!(" --at-least {least}"));
            format!(" --count {}{}", size.count, least.unwrap_or_default())
        });
        let words = words.into_iter().flatten();
        words.chain(labels).chain(size).collect()
    }

    /// The name of the account that pays, and the region where it runs.
    pub fn place(&self, config: &Config) -> Result<(String, String), Wrong> {
        let (name, account) = account(config, self.account.as_ref())?;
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
}

/// The account that pays: this one, or the default one.
pub(crate) fn account<'c>(
    config: &'c Config,
    named: Option<&String>,
) -> Result<(String, &'c Account), Wrong> {
    let write = "a table [accounts.<name>] with provider, profile and region";
    let missing = |what: String, fix: String| Wrong::at(Field::Account, what, fix);
    let Some(name) = named.or(config.defaults.account.as_ref()) else {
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
        if config.servers.contains_key(name) {
            return Wrong {
                field: Some(Field::Account),
                refusal: is_no_account(name),
            };
        }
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
