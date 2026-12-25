//! What a person asks about money: the bill, the credits, what still bills without a server, and reports.
//!
//! A provider is asked only because somebody said so. What it answers is kept first, and every screen then
//! shows what is kept, so a question that fails leaves the older answer standing with its date.

use std::{collections::BTreeMap, time::Duration};

use anyrig_base::{
    home::Home,
    kept_proof::{FoundKept, KeptProof},
    proof::{Found, Proof},
};
use anyrig_caps::Book;
use anyrig_config::{Account, Config};
use anyrig_lifecycle::lost_kept;
use anyrig_money::{
    Bills, Comparison, CreditChanged, Credits, Desk, Format, HoursSeen, Month, NewCredit, Report,
    Rows, add_credit, export,
    fetch::{self, How},
    remove_credit,
};
use anyrig_store::{Records, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::cost,
};
use jiff::{Timestamp, tz::TimeZone};

use crate::{
    Providers,
    ask::{Ask, at_once},
    run,
    types::no_account,
};

mod still;

pub use still::still_billing;

/// How long one account may take. All of them are asked at the same time. The question goes on without the one who
/// asked, so in a program that stays, a later answer is still kept.
pub const LIMIT: Duration = Duration::from_secs(60);
/// The same for a program that ends with its answer. The question would end with it, and an answer that is paid for
/// would be lost. Each request to a provider gives up by itself after about a minute, so this is only the last
/// resort for a bill of many pages.
pub const TO_THE_END: Duration = Duration::from_secs(15 * 60);

/// Whose bill, and of which month.
#[derive(Clone, Debug, Default)]
pub struct Whose {
    /// The month that runs now when it is left out.
    pub month: Option<Month>,
    /// Every account of the config when it is left out.
    pub account: Option<String>,
}

/// A question to the providers that somebody asked for.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub how: How,
    /// The price that this person or program saw and said yes to. A question that costs more is not asked.
    pub agreed: Usd,
}

/// Works on the records of this home as they stand now. The proofs are read first, so that none of a start that is
/// under way looks lost.
fn at_desk<T>(
    providers: Providers,
    home: &Home,
    config: &Config,
    work: impl FnOnce(Desk<'_>, &Records, &Book<'_>) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let mut lost = home.proofs()?;
    let store = Store::open(home)?;
    let records = store.list(false)?;
    lost.retain(|id| !records.know(id));
    let lost_kept = lost_kept(home, &store, &records)?;
    let mut things = Vec::new();
    for id in &lost {
        if let Found::Whole(proof) = Proof::read(home, id)?
            && let Some(made) = proof.made
        {
            things.push(made.id);
            things.extend(made.parts);
        }
    }
    for id in &lost_kept {
        if let FoundKept::Whole(proof) = KeptProof::read(home, id)?
            && let Some(made) = proof.made
        {
            things.push(made.id);
            things.extend(made.parts);
        }
    }
    let (now, zone) = (now(providers, home), TimeZone::system());
    let book = Book::open(&records, &lost, config, now, &zone)?.and_lost_kept(&lost_kept);
    let desk = Desk {
        store: &store,
        config,
        now,
        zone: &zone,
        lost: &things,
    };
    work(desk, &records, &book)
}

fn now(providers: Providers, home: &Home) -> Timestamp {
    (providers.clock)(home.root()).now()
}

fn picked<'a>(
    config: &'a Config,
    only: Option<&'a str>,
) -> Result<Vec<(&'a String, &'a Account)>, Refusal> {
    if let Some(name) = only
        && !config.accounts.contains_key(name)
    {
        return Err(no_account(config, name));
    }
    if config.accounts.is_empty() {
        return Err(Refusal::new(
            Cause::Usage,
            "config.toml has no account yet, so there is no bill and no credit",
            "Write a table [accounts.<name>] with provider, profile and region into it",
        ));
    }
    let all = config.accounts.iter();
    Ok(all
        .filter(|(name, _)| only.is_none_or(|only| only == name.as_str()))
        .collect())
}

/// The bill of each account beside anyrig's own count. Without `how` nobody is asked, and it shows what is kept.
pub fn bills(
    providers: Providers,
    home: &Home,
    config: &Config,
    whose: &Whose,
    asked: Option<Asked>,
    limit: Duration,
) -> Result<Bills, Refusal> {
    let accounts = picked(config, whose.account.as_deref())?;
    let now = now(providers, home);
    let running = Month::at(now, &TimeZone::system());
    let month = whose.month.unwrap_or(running);
    if month > running {
        return Err(Refusal::new(
            Cause::Usage,
            format!("{month} has not begun, so nobody billed it"),
            "Name a month that has begun, such as the running one",
        ));
    }
    let known = accounts
        .iter()
        .map(|(_, account)| billing(providers, home, account));
    let known: Vec<_> = known.collect();
    let kept = |mut problems: BTreeMap<String, Refusal>| {
        at_desk(providers, home, config, |desk, _, book| {
            let rows = accounts
                .iter()
                .zip(&known)
                .map(|((name, account), billing)| {
                    let billing = billing.as_ref();
                    Comparison::of(
                        desk,
                        book,
                        month,
                        anyrig_money::Account {
                            name,
                            provider: &account.provider,
                            profile: &account.profile,
                            billing: billing
                                .map(|(zone, cost)| (zone.as_str(), *cost))
                                .map_err(Clone::clone),
                            problem: problems.remove(*name),
                        },
                    )
                });
            let rows = rows.collect::<Result<_, _>>()?;
            Bills::of(desk, month, rows)
        })
    };
    let Some(Asked { how, agreed }) = asked else {
        return kept(BTreeMap::new());
    };
    let before = kept(BTreeMap::new())?;
    let price = match how {
        How::IfOld => before.due_question,
        How::Again => before.next_question,
    };
    if price > agreed {
        return Err(Refusal::new(
            Cause::Usage,
            format!(
                "The providers charge up to {} for this question, and nobody agreed to that",
                cost(price)
            ),
            "Look at the price, then say yes to it",
        ));
    }
    kept(ask(
        providers,
        home,
        &accounts,
        limit,
        move |ask| run(async { ask.bill(month).await }),
        how,
        now,
    ))
}

/// The zone in which the provider cuts its months and what a question costs, which it says without a network.
fn billing(providers: Providers, home: &Home, account: &Account) -> Result<(String, Usd), Refusal> {
    can_be_used(providers, account)?;
    let provider = providers.of(account, home)?;
    let billing = fetch::billing(&*provider)?;
    Ok((billing.zone().to_owned(), billing.price_of_asking()))
}

fn can_be_used(providers: Providers, account: &Account) -> Result<(), Refusal> {
    if (providers.is_built)(&account.provider) {
        return Ok(());
    }
    let title = (providers.title)(&account.provider);
    Err(Refusal::new(
        Cause::Unsupported,
        format!("This version of anyrig cannot use {title} yet"),
        "Update anyrig when a version with it is out: anyrig update",
    ))
}

/// What each account has left. Without `how` nobody is asked, and it shows what is kept.
pub fn credits(
    providers: Providers,
    home: &Home,
    config: &Config,
    how: Option<How>,
    limit: Duration,
) -> Result<Credits, Refusal> {
    credits_of(providers, home, config, how, limit, |_| true)
}

/// The same, and only the accounts that are meant are asked. Of the others stands there what is kept.
pub(crate) fn credits_of(
    providers: Providers,
    home: &Home,
    config: &Config,
    how: Option<How>,
    limit: Duration,
    is_meant: impl Fn(&str) -> bool,
) -> Result<Credits, Refusal> {
    let mut accounts = picked(config, None)?;
    accounts.retain(|(name, _)| is_meant(name));
    let now = now(providers, home);
    let mut problems = match how {
        None => BTreeMap::new(),
        Some(how) => ask(
            providers,
            home,
            &accounts,
            limit,
            |ask| run(async { ask.balances().await }),
            how,
            now,
        ),
    };
    // One that cannot tell is said to be so also when nobody asks.
    for (name, account) in &accounts {
        if !problems.contains_key(*name)
            && let Err(why) = billing(providers, home, account)
        {
            problems.insert((*name).clone(), why);
        }
    }
    at_desk(providers, home, config, |desk, _, book| {
        Credits::read(desk, book, problems)
    })
}

/// Asks these accounts at once and gives back why some of them did not answer, by name. What the others said is
/// kept by then.
fn ask(
    providers: Providers,
    home: &Home,
    accounts: &[(&String, &Account)],
    limit: Duration,
    work: impl Fn(&fetch::Ask<'_>) -> Result<(), Refusal> + Copy + Send + 'static,
    how: How,
    began: Timestamp,
) -> BTreeMap<String, Refusal> {
    let asks = accounts.iter().map(|(name, account)| {
        let title = (providers.title)(&account.provider);
        let whom = format!("{title} for account {name}");
        let (home, account) = (home.clone(), (*account).clone());
        let ask: Ask<()> = Box::new(move || {
            can_be_used(providers, &account)?;
            let provider = providers.of(&account, &home)?;
            let clock = (providers.clock)(home.root());
            work(&fetch::Ask {
                home: &home,
                provider: &*provider,
                profile: &account.profile,
                began,
                clock: &*clock,
                how,
            })
        });
        (whom, ask)
    });
    let answers = at_once(asks.collect(), limit);
    let names = accounts.iter().map(|(name, _)| (*name).clone());
    names
        .zip(answers)
        .filter_map(|(name, answer)| Some((name, answer.err()?)))
        .collect()
}

pub fn enter_credit(
    providers: Providers,
    home: &Home,
    config: &Config,
    new: &NewCredit,
) -> Result<CreditChanged, Refusal> {
    at_desk(providers, home, config, |desk, _, _| add_credit(desk, new))
}

pub fn forget_credit(
    providers: Providers,
    home: &Home,
    config: &Config,
    id: &str,
) -> Result<CreditChanged, Refusal> {
    at_desk(providers, home, config, |desk, _, _| {
        remove_credit(desk, id)
    })
}

/// Reads what somebody saw of the servers from this moment on. The crate that keeps it builds on this one, so each
/// face hands its function in, and all of them hand in the same.
pub type ReadHours = fn(&Store, &Records, &Config, Timestamp) -> Result<HoursSeen, Refusal>;

/// Where the time and the money went, from the records alone. `ask` gets this moment and this computer's zone, and
/// says from them what the report is about.
pub fn report(
    providers: Providers,
    home: &Home,
    config: &Config,
    hours: ReadHours,
    ask: impl FnOnce(Timestamp, &TimeZone) -> Result<anyrig_money::Ask, Refusal>,
) -> Result<Report, Refusal> {
    at_desk(providers, home, config, |desk, records, book| {
        let ask = ask(desk.now, desk.zone)?;
        let seen = hours(desk.store, records, config, ask.from)?;
        Report::make(desk, book, &ask, &seen)
    })
}

/// The same as the text of a file.
pub fn report_file(
    providers: Providers,
    home: &Home,
    config: &Config,
    hours: ReadHours,
    ask: impl FnOnce(Timestamp, &TimeZone) -> Result<anyrig_money::Ask, Refusal>,
    what: (Rows, Format),
) -> Result<String, Refusal> {
    at_desk(providers, home, config, |desk, records, book| {
        let ask = ask(desk.now, desk.zone)?;
        let seen = hours(desk.store, records, config, ask.from)?;
        export(desk, records, book, &ask, &seen, what)
    })
}
