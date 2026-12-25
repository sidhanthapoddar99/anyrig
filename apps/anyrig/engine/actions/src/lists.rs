//! The list of types of each account and region: the kept one while it is fresh, and else a new one from the
//! provider. All questions go out at once, and one account never gets more than a few of them together.

use std::{collections::BTreeMap, time::Duration};

use anyrig_base::home::Home;
use anyrig_catalog::{lists, lists::List, regions as kept};
use anyrig_config::{Account, Config};
use anyrig_lifecycle::at_own_rates;
use anyrig_provider_contract::{Failure, FailureKind, Offer, Region};
use anyrig_store::{
    Store,
    catalog::{ListKey, OfferRow, RegionRow},
};
use anyrig_types::cause::{Cause, Refusal};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::{
    Providers,
    ask::{Ask, at_once, within},
    run,
    share::{Heard, MOMENT, Question, ask_within},
};

/// The word for every region that is on.
pub const ANY: &str = "any";
/// How many regions of one account are asked at the same time. More of them only meet the provider's own limit.
pub(crate) const LANES: usize = 6;
const WAIT: &str = "Wait a minute, then ask again";

/// When the providers are asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Asking {
    /// Those whose list is not fresh.
    #[default]
    WhenOld,
    /// All of them for their types, and an answer that somebody got a moment ago will do.
    Now,
    /// All of them, for an answer that nobody had before.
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
    /// Its rates say what a unit is worth to this person.
    pub(crate) config: &'a Config,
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
    /// Why it is an old answer, when the provider was asked and only said to slow down.
    pub(crate) old: Option<String>,
}

/// The answers to these questions, with the reason beside each one that is old.
type Told = Vec<(ListKey, Result<Heard<Vec<Offer>>, Refusal>)>;

/// The kept list, at what each type costs this person. What is kept are the provider's own words, and each look reads
/// them with the rates of the config of now, so a list and a start never show two prices.
pub(crate) fn read(store: &Store, config: &Config, key: &ListKey) -> Result<Option<List>, Refusal> {
    let Some(mut list) = lists::read(store, key)? else {
        return Ok(None);
    };
    let at_rate = |row: OfferRow| {
        if row.own_price.is_none() {
            return row;
        }
        let mut one = [lists::offer(row)];
        at_own_rates(&mut one, config);
        let [one] = one;
        lists::row(one)
    };
    list.offers = list.offers.into_iter().map(at_rate).collect();
    Ok(Some(list))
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
        Ok(self.providers.of(account, self.home)?.offers_stay())
    }

    /// The regions of each account: the kept ones while they are fresh, and else the ones the provider names now.
    /// One that cannot name any has a refusal in its place.
    pub(crate) fn regions(
        &self,
        accounts: &[Named],
    ) -> Result<Vec<Result<Vec<RegionRow>, Refusal>>, Refusal> {
        let mut out: Vec<Option<Result<Vec<RegionRow>, Refusal>>> = Vec::new();
        let (mut places, mut asks) = (Vec::new(), Vec::<(String, Ask<Vec<Region>>)>::new());
        for (at, named) in accounts.iter().enumerate() {
            let account = &named.1;
            let rows = self.store.regions(&account.provider, &account.profile)?;
            let is_enough = match self.asking {
                Asking::WhenOld | Asking::Now => kept::is_fresh(&rows, self.now),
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
            let (providers, home, limit) = (self.providers, self.home.clone(), self.limit);
            let account = account.clone();
            let ask: Ask<Vec<Region>> = Box::new(move || {
                let question = Question {
                    list: "regions",
                    provider: &account.provider,
                    profile: &account.profile,
                    region: "",
                };
                let heard = ask_within(&home, question, MOMENT, limit, |left| {
                    let provider = providers.of(&account, &home)?;
                    match provider.market() {
                        Some(market) => run(within(left, market.regions())),
                        None => Err(provider.cannot("name its regions").into()),
                    }
                })?;
                Ok(heard.answer)
            });
            places.push(at);
            asks.push((whom(self, named), ask));
        }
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
        let mut asks: Vec<(String, Ask<Told>)> = Vec::new();
        let mut asked: Vec<Vec<ListKey>> = Vec::new();
        let mut stays = BTreeMap::new();
        let mut old_ones = BTreeMap::new();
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
                    Asking::Now | Asking::Always => true,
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
                    let (providers, home, limit) = (self.providers, self.home.clone(), self.limit);
                    let account = account.clone();
                    let ask: Ask<Told> =
                        Box::new(move || ask_lane(providers, &home, &account, lane, limit));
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
                        match answer {
                            Ok(Heard { answer, old: None }) => {
                                lists::keep(self.store, &key, Ok(answer), self.now)?;
                            }
                            // Kept as a new one it would say of old prices that they are of this moment.
                            Ok(Heard { old: Some(why), .. }) => {
                                let slow = Refusal::new(Cause::RateLimited, &why, WAIT);
                                lists::keep(self.store, &key, Err(&slow), self.now)?;
                                old_ones.insert(key, why);
                            }
                            Err(why) => lists::keep(self.store, &key, Err(&why), self.now)?,
                        }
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
            self.fill(one, wanted, (&stays, &old_ones))?;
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
            old: None,
        }
    }

    /// Reads what is kept now, after everybody was asked.
    fn fill(
        &self,
        one: &mut Got,
        wanted: &[(Named, Vec<String>)],
        (stays, old_ones): (
            &BTreeMap<String, SignedDuration>,
            &BTreeMap<ListKey, String>,
        ),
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
        one.old = old_ones.get(&key).cloned();
        one.list = read(self.store, self.config, &key)?;
        let Some(list) = &one.list else {
            if one.problem.is_none() {
                one.problem = Some(never_asked(&one.account, &format!("for {region}")));
            }
            return Ok(());
        };
        let stay = stays.get(&one.account);
        // One that turned out to be wrong is not true any more, however young it is.
        one.is_fresh = list.row.problem.is_none()
            && stay.is_some_and(|stay| lists::is_fresh(&list.row, *stay, self.now));
        // An old answer says itself why it is one, and nothing is wrong with the account then.
        if one.problem.is_none() && (one.old.is_none() || list.row.as_of.is_none()) {
            one.problem.clone_from(&list.row.problem);
        }
        // Without one answer there is no list, and an empty one would look as if nothing were rented there.
        if list.row.as_of.is_none() {
            one.list = None;
        }
        Ok(())
    }
}

/// Asks for a few lists of one account, one after the other. Several programs that ask for the same at the same moment
/// ask the provider once.
fn ask_lane(
    providers: Providers,
    home: &Home,
    account: &Account,
    lane: Vec<(bool, ListKey)>,
    limit: Duration,
) -> Result<Told, Refusal> {
    let provider = providers.of(account, home)?;
    let mut told = Vec::new();
    for (is_anew, key) in lane {
        // An answer that may come from the provider's own file is none for somebody who wants a new one.
        let (list, fresh) = if is_anew {
            ("offers-anew", Duration::ZERO)
        } else {
            ("offers", MOMENT)
        };
        let question = Question {
            list,
            provider: &key.provider,
            profile: &key.profile,
            region: &key.region,
        };
        let answer = ask_within(home, question, fresh, limit, |left| {
            run(within(left, async {
                if is_anew {
                    provider.offers_anew(&key.region).await
                } else {
                    provider.offers(&key.region).await
                }
            }))
        });
        told.push((key, answer));
    }
    Ok(told)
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
