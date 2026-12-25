//! Whether each account can be used: whose login it is, whether it may start a server, and what is missing. The
//! providers are asked and nothing is started.

use std::time::Duration;

use anyrig_base::{clock::Clock, home::Home, random};
use anyrig_config::{Account, Config};
use anyrig_lifecycle::SHORTEST;
use anyrig_provider_contract::{Failure, FailureKind, Keys, Order, Provider};
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    words::clean,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Providers,
    ask::{Ask, at_once},
    calls::{self, Called},
    run,
};

/// How long one account may take. All of them are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(45);

/// An account in the config, as its provider sees it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Checked {
    /// Its name in the config.
    pub account: String,
    pub provider: String,
    /// What people call the provider.
    pub title: String,
    /// The name of the login in the provider's own config.
    pub profile: String,
    pub region: Option<String>,
    pub state: State,
    /// The state in words.
    pub says: String,
    /// The account that the login opens, by the provider's own ID. Nothing when it did not say so.
    pub account_id: Option<String>,
    /// Whether the login may start a server there. Nothing when nobody can tell.
    pub may_start: Option<bool>,
    /// The type of server that it was asked about. Nothing was started.
    pub asked_about: Option<String>,
    /// What is missing or could not be found out, each with what to do about it.
    pub missing: Vec<Refusal>,
    /// How many calls anyrig made with this login, for each limit that the provider publishes.
    pub calls: Vec<Called>,
    /// The command with which a person signs in there, when the login is missing or has run out and anyrig can
    /// start that sign-in. No screen starts it, because it needs a terminal of its own.
    pub sign_in: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// It is logged in, and it may start servers.
    Ready,
    /// Something is missing before a server can start.
    NotReady,
    /// The provider gave no clear answer.
    CannotTell,
    /// This version of anyrig cannot use that provider yet.
    NotBuilt,
    /// Nobody asked the provider.
    NotAsked,
}

impl State {
    pub const ALL: [Self; 5] = [
        Self::Ready,
        Self::NotReady,
        Self::CannotTell,
        Self::NotBuilt,
        Self::NotAsked,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NotReady => "not ready",
            Self::CannotTell => "cannot tell",
            Self::NotBuilt => "not built yet",
            Self::NotAsked => "not asked",
        }
    }
}

/// What a provider said about one account.
#[derive(Debug, Default)]
struct Said {
    account_id: Option<String>,
    may_start: Option<bool>,
    asked_about: Option<String>,
    missing: Vec<Refusal>,
    /// Whether one of them has to be done before a server can start.
    lacks: bool,
    /// Whether anyrig can start the sign-in that is missing.
    signs_in: bool,
}

/// Asks about every account of the config at once, and waits no longer than `limit` for any of them.
pub fn check(providers: Providers, home: &Home, config: &Config, limit: Duration) -> Vec<Checked> {
    let usable = |account: &Account| (providers.is_built)(&account.provider);
    let accounts = config.accounts.iter();
    let asks = accounts.filter(|(_, account)| usable(account));
    let asks = asks.map(|(name, account)| {
        let (home, account) = (home.clone(), account.clone());
        let whom = format!(
            "{} for account {name}",
            (providers.title)(&account.provider)
        );
        let ask: Ask<Said> = Box::new(move || {
            let provider = providers.of(&account, &home)?;
            let clock = (providers.clock)(home.root());
            run(async { Ok(ask(&*provider, &*clock, account.region.as_deref()).await) })
        });
        (whom, ask)
    });
    let mut answers = at_once(asks.collect(), limit).into_iter();
    let mut all = unasked(providers, config);
    let asked = all.iter_mut().filter(|one| one.state == State::NotAsked);
    for (one, answer) in asked.zip(&mut answers) {
        let said = answer.unwrap_or_else(|why| Said {
            missing: vec![why],
            ..Said::default()
        });
        // What the config itself lacks stands there already.
        let is_ready = said.may_start == Some(true) && one.missing.is_empty();
        let lacks = said.lacks || said.may_start == Some(true) && !one.missing.is_empty();
        one.state = match (is_ready, lacks) {
            (true, _) => State::Ready,
            (false, true) => State::NotReady,
            (false, false) => State::CannotTell,
        };
        one.says = one.state.word().to_owned();
        one.account_id = said.account_id;
        one.may_start = said.may_start;
        one.asked_about = said.asked_about;
        if said.signs_in {
            one.sign_in = Some(format!("anyrig login {}", clean(&one.account)));
        }
        let missing = said.missing.into_iter().map(|mut why| {
            if let Some(command) = one.sign_in.as_ref().filter(|_| is_login(why.cause)) {
                why.fix = format!("Sign in, in a terminal: {command}");
            }
            why
        });
        let missing: Vec<_> = missing.collect();
        one.missing.splice(0..0, missing);
    }
    // After the question, so that its own calls are in the count.
    let counted = calls::read(home, &*(providers.clock)(home.root()));
    for one in &mut all {
        let is_its = |call: &&Called| call.provider == one.provider && call.profile == one.profile;
        one.calls = counted.iter().filter(is_its).cloned().collect();
    }
    all
}

/// What the config alone says about its accounts. Nobody is asked.
pub fn unasked(providers: Providers, config: &Config) -> Vec<Checked> {
    let one = |(name, account): (&String, &Account)| {
        let title = (providers.title)(&account.provider);
        let mut missing = Vec::new();
        let state = if (providers.is_built)(&account.provider) {
            missing.extend(anyrig_caps::covered(config, name).err());
            State::NotAsked
        } else {
            missing.push(Refusal::new(
                Cause::Unsupported,
                format!("This version of anyrig cannot use {title} yet"),
                "Update anyrig when a version with it is out: anyrig update",
            ));
            State::NotBuilt
        };
        Checked {
            account: name.clone(),
            provider: account.provider.clone(),
            title: title.to_owned(),
            profile: account.profile.clone(),
            region: account.region.clone(),
            state,
            says: state.word().to_owned(),
            account_id: None,
            may_start: None,
            asked_about: None,
            missing,
            calls: Vec::new(),
            sign_in: None,
        }
    };
    config.accounts.iter().map(one).collect()
}

async fn ask(provider: &dyn Provider, clock: &dyn Clock, region: Option<&str>) -> Said {
    let mut said = Said::default();
    match provider.account_id().await {
        Ok(id) => said.account_id = Some(id),
        Err(why) => {
            said.lacks = is_lacking(why.kind);
            let has_none = matches!(why.kind, FailureKind::NoLogin | FailureKind::LoginExpired);
            // Nothing while something else has to be done first, and then the provider's own words say what.
            said.signs_in = has_none && provider.sign_in().is_some();
            said.missing.push(told(why));
            return said;
        }
    }
    let Some(region) = region else {
        said.missing.push(Refusal::new(
            Cause::Usage,
            "The account has no region, so nobody could ask whether it may start a server",
            "Set its `region` in config.toml, or give one with each start",
        ));
        return said;
    };
    let Some(server_type) = provider.usual_type() else {
        said.missing.push(Refusal::new(
            Cause::Unsupported,
            "This provider cannot be asked whether a server may start",
            "Start one, and it says so then",
        ));
        return said;
    };
    said.asked_about = Some(server_type.to_owned());
    let now = clock.now();
    let tag = match random::record_id(now) {
        Ok(tag) => tag,
        Err(why) => {
            said.missing.push(why);
            return said;
        }
    };
    let order = Order {
        name: format!("anyrig-{tag}"),
        tag,
        project: None,
        server_type: server_type.to_owned(),
        region: region.to_owned(),
        capacity: Capacity::OnDemand,
        // The shortest that every start has, or that this provider takes.
        end: now + provider.ends().shortest.max(SHORTEST),
        keys: Keys {
            login: String::new(),
            host: String::new(),
        },
        boot: String::new(),
        wishes: anyrig_provider_contract::Wishes::default(),
    };
    match provider.may_start(&order).await {
        Ok(()) => said.may_start = Some(true),
        Err(all) => {
            said.lacks = all.iter().any(|why| is_lacking(why.kind));
            said.may_start = said.lacks.then_some(false);
            said.missing.extend(all.into_iter().map(told));
        }
    }
    said
}

const fn is_login(cause: Cause) -> bool {
    matches!(cause, Cause::NoLogin | Cause::LoginExpired)
}

/// Whether a person has to do something before a server can start. The others say nothing about the account, or
/// only something about this one type at this moment.
const fn is_lacking(kind: FailureKind) -> bool {
    match kind {
        FailureKind::NoLogin
        | FailureKind::LoginExpired
        | FailureKind::NotAllowed
        | FailureKind::NotSetUp
        | FailureKind::QuotaFull => true,
        FailureKind::NoAnswer
        | FailureKind::Unreachable
        | FailureKind::RateLimited
        | FailureKind::NoCapacity
        | FailureKind::WrongRegion
        | FailureKind::Unsupported => false,
    }
}

/// Nothing was started here, so an answer that did not come leaves nothing behind.
fn told(failure: Failure) -> Refusal {
    let is_unclear = failure.kind == FailureKind::NoAnswer;
    let mut refusal = Refusal::from(failure);
    if is_unclear {
        "Ask again in a few minutes".clone_into(&mut refusal.fix);
    }
    refusal
}
