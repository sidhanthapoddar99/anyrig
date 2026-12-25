//! Asks each account something that a list shows: which accounts are meant, in which region, and all at once.

use std::time::Duration;

use anyrig_base::{clock::Clock, home::Home};
use anyrig_config::Config;
use anyrig_lifecycle::Lifecycle;
use anyrig_provider_contract::Provider;
use anyrig_types::cause::{Cause, Refusal};

use crate::{
    Providers,
    ask::{Ask, at_once},
    share::{Heard, MOMENT, fresh},
    types::no_account,
};

/// Which accounts to ask. What is left out is every one, each in its own region.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whose {
    pub account: Option<String>,
    pub region: Option<String>,
    /// Somebody asks in front of a screen, which keeps the last answer itself. One of a minute ago tells them nothing
    /// new then.
    pub again: bool,
}

/// One login in one region, and how it is asked.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    pub(crate) home: &'a Home,
    pub(crate) provider: &'a dyn Provider,
    pub(crate) profile: &'a str,
    pub(crate) region: &'a str,
    /// Whoever asks reads it beside the question, because one may wait for a while before it is asked.
    pub(crate) clock: &'a dyn Clock,
    /// How old an answer may be that somebody else got.
    pub(crate) fresh: Duration,
}

impl<'a> Place<'a> {
    /// Where a start would go, for a question about this kind of list.
    pub(crate) fn of_a_start(
        life: &'a Lifecycle<'_>,
        profile: &'a str,
        region: &'a str,
        list: &str,
    ) -> Self {
        Self {
            home: life.home,
            provider: life.provider,
            profile,
            region,
            clock: life.clock,
            fresh: fresh(list),
        }
    }
}

/// An account that was asked, and what it said.
pub(crate) struct Answered<T> {
    pub(crate) account: String,
    pub(crate) provider: String,
    pub(crate) region: Option<String>,
    pub(crate) said: Result<Heard<T>, Refusal>,
}

/// What one place says. `None` where the provider has no such list.
type Said<T> = Result<Option<Heard<T>>, Refusal>;

/// Asks every account that is meant, and waits no longer than `limit` for any of them. `none` is what is said of a
/// provider, by its title, that has no such list.
pub(crate) fn each<T: Send + 'static>(
    providers: Providers,
    home: &Home,
    config: &Config,
    (whose, list): (&Whose, &'static str),
    limit: Duration,
    ask: fn(&Place<'_>, Duration) -> Said<T>,
    none: fn(&str) -> Refusal,
) -> Result<Vec<Answered<T>>, Refusal> {
    if let Some(name) = &whose.account
        && !config.accounts.contains_key(name)
    {
        return Err(no_account(config, name));
    }
    let fresh = if whose.again { MOMENT } else { fresh(list) };
    let is_meant = |name: &String| whose.account.as_ref().is_none_or(|its| its == name);
    let accounts = config.accounts.iter().filter(|(name, _)| is_meant(name));
    let (mut asked, mut asks) = (Vec::new(), Vec::new());
    for (name, account) in accounts {
        let title = (providers.title)(&account.provider);
        let region = whose.region.clone().or_else(|| account.region.clone());
        asked.push((name.clone(), account.provider.clone(), region.clone()));
        let whom = format!("{title} for account {name}");
        let (home, account, name) = (home.clone(), account.clone(), name.clone());
        let work: Ask<Heard<T>> = Box::new(move || {
            let region = region.ok_or_else(|| no_region(&name))?;
            let provider = (providers.open)(&account.provider, &account.profile, home.root())?;
            let clock = (providers.clock)(home.root());
            let place = Place {
                home: &home,
                provider: &*provider,
                profile: &account.profile,
                region: &region,
                clock: &*clock,
                fresh,
            };
            ask(&place, limit)?.ok_or_else(|| none((providers.title)(&account.provider)))
        });
        asks.push((whom, work));
    }
    let answers = at_once(asks, limit).into_iter();
    let all = asked.into_iter().zip(answers);
    let all = all.map(|((account, provider, region), said)| Answered {
        account,
        provider,
        region,
        said,
    });
    Ok(all.collect())
}

fn no_region(account: &str) -> Refusal {
    Refusal::new(
        Cause::Usage,
        format!("Account {account} has no region"),
        format!("Give one with --region, or set accounts.{account}.region in config.toml"),
    )
}
