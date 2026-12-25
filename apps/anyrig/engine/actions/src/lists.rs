//! The list of types of each account and region: the kept one while it is fresh, and else a new one from the
//! provider. All questions go out at once, and one account never gets more than a few of them together.

use std::{collections::BTreeMap, time::Duration};

use anyrig_base::home::Home;
use anyrig_catalog::{lists, lists::List, regions as kept};
use anyrig_config::{Account, Config};
use anyrig_provider_contract::{Failure, FailureKind, Offer, Region};
use anyrig_store::{
    Store,
    catalog::{ListKey, RegionRow},
};
use anyrig_types::cause::{Cause, Refusal};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::{
    Providers,
    ask::{Ask, at_once},
    run,
};

/// The word for every region that is on.
pub const ANY: &str = "any";
/// How many regions of one account are asked at the same time. More of them only meet the provider's own limit.
const LANES: usize = 6;

/// When the providers are asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Asking {
    /// Those whose list is not fresh.
    #[default]
    WhenOld,
    /// All of them.
    Always,
    /// None of them. Only what is kept counts.
    Never,
}

/// An account of the config, by its name.
pub(crate) type Named = (String, Account);

/// What everything here needs.
#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub(crate) providers: Providers,
    pub(crate) home: &'a Home,
    pub(crate) store: &'a Store,
    pub(crate) now: Timestamp,
    pub(crate) asking: Asking,
    pub(crate) limit: Duration,
}

/// The list of one account and region, as it stands after everybody was asked.
#[derive(Clone, Debug)]
pub(crate) struct Got {
    pub(crate) account: String,
    pub(crate) provider: String,
    pub(crate) region: Option<String>,
    /// Nothing when nobody ever got an answer.
    pub(crate) list: Option<List>,
    pub(crate) is_fresh: bool,
    pub(crate) problem: Option<Refusal>,
}

/// The accounts that are meant: the one with this name, or all.
pub(crate) fn meant(config: &Config, only: Option<&str>) -> Result<Vec<Named>, Refusal> {
    if let Some(name) = only
        && !config.accounts.contains_key(name)
    {
        return Err(crate::types::no_account(config, name));
    }
    let accounts = config.accounts.iter();
    let accounts: Vec<_> = accounts
        .filter(|(name, _)| only.is_none_or(|its| its == *name))
        .map(|(name, account)| (name.clone(), account.clone()))
        .collect();
    if accounts.is_empty() {
        return Err(Refusal::new(
            Cause::Usage,
            "config.toml has no account yet, so there is nobody to ask",
            "Write a table [accounts.<name>] with provider, profile and region into it",
        ));
    }
    Ok(accounts)
}

fn whom(around: &Around<'_>, (name, account): &Named) -> String {
    let title = (around.providers.title)(&account.provider);
    format!("{title} for account {name}")
}

impl Around<'_> {
    /// How long a list of this provider stays true. It asks nobody.
    fn stays(&self, account: &Account) -> Result<SignedDuration, Refusal> {
        let provider = &account.provider;
        let open = (self.providers.open)(provider, &account.profile, self.home.root())?;
        Ok(open.offers_stay())
    }

    /// The regions of each account: the kept ones while they are fresh, and else the ones the provider names now.
    /// One that cannot name any has a refusal in its place.
    pub(crate) fn regions(
        &self,
        accounts: &[Named],
    ) -> Result<Vec<Result<Vec<RegionRow>, Refusal>>, Refusal> {
        let mut out: Vec<Option<Result<Vec<RegionRow>, Refusal>>> = Vec::new();
        let mut asks: Vec<(usize, (String, Ask<Vec<Region>>))> = Vec::new();
        for (at, named) in accounts.iter().enumerate() {
            let account = &named.1;
            let rows = self.store.regions(&account.provider, &account.profile)?;
            let is_enough = match self.asking {
                Asking::WhenOld => kept::is_fresh(&rows, self.now),
                Asking::Always => false,
                Asking::Never => !rows.is_empty(),
            };
            if is_enough {
                out.push(Some(Ok(rows)));
                continue;
            }
            if self.asking == Asking::Never {
                out.push(Some(Err(never_asked(&named.0, "for its regions"))));
                continue;
            }
            out.push(None);
            let (open, home, account) = (self.providers.open, self.home.clone(), account.clone());
            let ask: Ask<Vec<Region>> = Box::new(move || {
                let provider = open(&account.provider, &account.profile, home.root())?;
                run(async {
                    match provider.market() {
                        Some(market) => Ok(market.regions().await?),
                        None => Err(provider.cannot("name its regions").into()),
                    }
                })
            });
            asks.push((at, (whom(self, named), ask)));
        }
        let (places, asks): (Vec<_>, Vec<_>) = asks.into_iter().unzip();
        for (at, answer) in places.into_iter().zip(at_once(asks, self.limit)) {
            let account = &accounts[at].1;
            let login = (account.provider.as_str(), account.profile.as_str());
            let old = self.store.regions(login.0, login.1)?;
            out[at] = Some(match answer {
                Ok(regions) => {
                    kept::keep(self.store, login, regions, self.now)?;
                    Ok(self.store.regions(login.0, login.1)?)
                }
                // Regions come and go so rarely that the old ones are still right.
                Err(_) if !old.is_empty() => Ok(old),
                Err(why) => Err(why),
            });
        }
        Ok(out
            .into_iter()
            .map(|one| one.unwrap_or_else(|| Err(Refusal::internal("A region was not asked for"))))
            .collect())
    }

    /// The list of every account in each of its regions.
    pub(crate) fn lists(&self, wanted: &[(Named, Vec<String>)]) -> Result<Vec<Got>, Refusal> {
        let mut out = Vec::new();
        let rows = self.store.lists()?;
        type Told = Vec<(ListKey, Result<Vec<Offer>, Refusal>)>;
        let mut asks: Vec<(String, Ask<Told>)> = Vec::new();
        let mut asked: Vec<Vec<ListKey>> = Vec::new();
        let mut stays = BTreeMap::new();
        for (named, regions) in wanted {
            let (name, account) = named;
            let key = |region: &String| ListKey {
                provider: account.provider.clone(),
                profile: account.profile.clone(),
                region: region.clone(),
            };
            let stay = self.stays(account);
            let row_of = |key: &ListKey| rows.iter().find(|row| row.key == *key);
            // A list that somebody wants anew, or that turned out to be wrong, may not come from a list that the
            // provider's own code keeps.
            let is_anew = |key: &ListKey| {
                self.asking == Asking::Always
                    || row_of(key).is_some_and(|row| row.problem.is_some())
            };
            let is_old = |key: &ListKey| {
                let row = row_of(key);
                // One with a problem is asked for again, because its provider may answer by now.
                let is_fresh = stay.as_ref().is_ok_and(|stay| {
                    let row = row.filter(|row| row.problem.is_none());
                    row.is_some_and(|row| lists::is_fresh(row, *stay, self.now))
                });
                match self.asking {
                    Asking::WhenOld => !is_fresh,
                    Asking::Always => true,
                    Asking::Never => false,
                }
            };
            // A login that cannot be opened is told once, and not for each region.
            if let Ok(stay) = &stay {
                stays.insert(name.clone(), *stay);
                let old: Vec<_> = regions.iter().map(key).filter(is_old).collect();
                let mut lanes = vec![Vec::new(); LANES.min(old.len())];
                for (at, key) in old.into_iter().enumerate() {
                    let lane = at % lanes.len().max(1);
                    lanes[lane].push(key);
                }
                for lane in lanes {
                    asked.push(lane.clone());
                    let lane: Vec<_> = lane.into_iter().map(|key| (is_anew(&key), key)).collect();
                    let (open, home) = (self.providers.open, self.home.clone());
                    let account = account.clone();
                    let ask: Ask<Told> = Box::new(move || {
                        let provider = open(&account.provider, &account.profile, home.root())?;
                        run(async {
                            let mut told = Vec::new();
                            for (is_anew, key) in lane {
                                let answer = if is_anew {
                                    provider.offers_anew(&key.region).await
                                } else {
                                    provider.offers(&key.region).await
                                };
                                told.push((key, answer.map_err(Refusal::from)));
                            }
                            Ok(told)
                        })
                    });
                    asks.push((whom(self, named), ask));
                }
            }
            if regions.is_empty() {
                out.push(self.got(named, None, stay.as_ref().err().cloned()));
            }
            for region in regions {
                out.push(self.got(named, Some(region.clone()), stay.as_ref().err().cloned()));
            }
        }
        for (keys, answer) in asked.into_iter().zip(at_once(asks, self.limit)) {
            match answer {
                Ok(told) => {
                    for (key, answer) in told {
                        lists::keep(self.store, &key, answer.as_ref().cloned(), self.now)?;
                    }
                }
                Err(why) => {
                    for key in keys {
                        lists::keep(self.store, &key, Err(&why), self.now)?;
                    }
                }
            }
        }
        for one in &mut out {
            self.fill(one, wanted, &stays)?;
        }
        Ok(out)
    }

    fn got(&self, named: &Named, region: Option<String>, problem: Option<Refusal>) -> Got {
        let problem = problem.or_else(|| {
            let name = &named.0;
            region.is_none().then(|| {
                Refusal::new(
                    Cause::Usage,
                    format!("Account {name} has no region"),
                    format!("Give one with --region, or set accounts.{name}.region in config.toml"),
                )
            })
        });
        Got {
            account: named.0.clone(),
            provider: named.1.provider.clone(),
            region,
            list: None,
            is_fresh: false,
            problem,
        }
    }

    /// Reads what is kept now, after everybody was asked.
    fn fill(
        &self,
        one: &mut Got,
        wanted: &[(Named, Vec<String>)],
        stays: &BTreeMap<String, SignedDuration>,
    ) -> Result<(), Refusal> {
        let account = wanted.iter().find(|(named, _)| named.0 == one.account);
        let (Some(((_, account), _)), Some(region)) = (account, &one.region) else {
            return Ok(());
        };
        let key = ListKey {
            provider: account.provider.clone(),
            profile: account.profile.clone(),
            region: region.clone(),
        };
        one.list = lists::read(self.store, &key)?;
        let Some(list) = &one.list else {
            if one.problem.is_none() {
                one.problem = Some(never_asked(&one.account, &format!("for {region}")));
            }
            return Ok(());
        };
        let stay = stays.get(&one.account);
        one.is_fresh = stay.is_some_and(|stay| lists::is_fresh(&list.row, *stay, self.now));
        if one.problem.is_none() {
            one.problem.clone_from(&list.row.problem);
        }
        // Without one answer there is no list, and an empty one would look as if nothing were rented there.
        if list.row.as_of.is_none() {
            one.list = None;
        }
        Ok(())
    }
}

fn never_asked(account: &str, what: &str) -> Refusal {
    Refusal::new(
        Cause::NotFound,
        format!("Account {account} was never asked {what}, and nobody is asked now"),
        "Ask without --offline",
    )
}

/// Whether this refusal only says that the provider has no such answer at all.
pub(crate) fn is_unsupported(why: &Refusal) -> bool {
    why.cause == Refusal::from(Failure::new(FailureKind::Unsupported, "")).cause
}
