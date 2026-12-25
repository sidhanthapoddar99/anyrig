//! What each account has left and until when: what its provider told, and what a person typed in.

mod entered;
mod lasting;
mod told;

use std::collections::BTreeMap;

use anyrig_caps::{Book, Money, sum};
use anyrig_store::money::{Of, USD};
use anyrig_types::cause::{Cause, Refusal};
use jiff::{Timestamp, civil::Date};
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Desk, Shown,
    grants::Lot,
    warn::{self, Pace},
};

pub use entered::{CreditChanged, NewCredit, add as add_credit, remove as remove_credit};
use told::{rate_of, told};

/// Everything that is known of what the accounts have left. Asking is another step, so this also works without a
/// network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Credits {
    pub accounts: Vec<AccountCredits>,
    /// What expires soon or will not last, in sentences.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct AccountCredits {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    /// The one that is lost first on top, and what is over last.
    pub credits: Vec<CreditView>,
    /// What is known, in a sentence, such as that nobody entered a credit.
    pub says: String,
    /// When the provider said it. Nothing when nobody has asked it, or when it tells nothing.
    #[schemars(with = "Option<String>")]
    pub read_at: Option<Timestamp>,
    /// Why the provider's part is missing or old, and what to do.
    pub problem: Option<Refusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Provider,
    /// A person typed it in.
    Entered,
}

impl Source {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Entered => "entered",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CreditState {
    Live,
    UsedUp,
    Expired,
}

impl CreditState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::UsedUp => "used up",
            Self::Expired => "expired",
        }
    }
}

/// One credit or balance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CreditView {
    /// For one that was typed in, what `anyrig credits remove` takes.
    pub id: String,
    pub name: String,
    pub source: Source,
    pub state: CreditState,
    pub left: Shown,
    /// True when less may be left, because something that anyrig does not see may use it too.
    pub at_most: bool,
    pub first: Option<Shown>,
    /// What goes off it in an hour right now, and how long it lasts at that.
    pub per_hour: Option<Shown>,
    pub lasts_seconds: Option<u64>,
    /// When it expires, or its next part does. Nothing is not known, and never means that it lasts for ever.
    #[schemars(with = "Option<String>")]
    pub expires: Option<Timestamp>,
    /// The day of that, on this computer's calendar.
    #[schemars(with = "Option<String>")]
    pub expires_on: Option<Date>,
    /// True when the date was worked out and nobody said it.
    pub is_about: bool,
    /// The expiry in words, such as `31 Jan 2027, in 29 days`, `about 10 Apr 2027` or `not known`.
    pub expires_text: String,
    /// What of it expires on that day. Less than `left` when it came in parts.
    pub expiring: Option<Shown>,
    pub days_left: Option<i64>,
    /// What it pays for, in the provider's own words. Empty when it pays for everything.
    pub only_for: Vec<String>,
}

/// A credit with what only the warnings need.
pub(crate) struct Known {
    pub(crate) view: CreditView,
    pub(crate) lots: Vec<Lot>,
    pub(crate) read_at: Option<Timestamp>,
}

impl Credits {
    /// Puts together what is kept. `problems` are those of the accounts that were just asked, by name.
    pub fn read(
        desk: Desk<'_>,
        book: &Book<'_>,
        mut problems: BTreeMap<String, Refusal>,
    ) -> Result<Self, Refusal> {
        let (mut accounts, mut warnings) = (Vec::new(), Vec::new());
        for (name, account) in &desk.config.accounts {
            let (known, read_at) = known(desk, book, name)?;
            let problem = problems.remove(name);
            let told = warn::sentences(desk, book, name, &known).into_iter();
            warnings.extend(told.map(|its| its.text));
            let mut credits: Vec<_> = known.into_iter().map(|one| one.view).collect();
            credits.sort_by_key(|one| {
                (
                    one.state != CreditState::Live,
                    one.expires.is_none(),
                    one.expires,
                )
            });
            accounts.push(AccountCredits {
                account: name.clone(),
                provider: account.provider.clone(),
                says: says(&credits, read_at, problem.as_ref()),
                credits,
                read_at,
                problem,
            });
        }
        Ok(Self { accounts, warnings })
    }
}

fn says(credits: &[CreditView], read_at: Option<Timestamp>, problem: Option<&Refusal>) -> String {
    let is_silent = problem.is_some_and(|why| why.cause == Cause::Unsupported);
    let text = match (credits.is_empty(), read_at, is_silent) {
        (true, None, true) => "The provider tells no credit, and nobody entered one",
        (true, None, false) => "Nobody has asked the provider yet, and nobody entered a credit",
        (true, Some(_), _) => "The provider says that no credit is left, and nobody entered one",
        (false, None, true) => "The provider tells no credit. These were entered by hand",
        (false, None, false) => "Nobody has asked the provider yet. These were entered by hand",
        (false, Some(_), _) => "",
    };
    text.to_owned()
}

/// Everything that is kept about one account, and when its provider was asked.
pub(crate) fn known(
    desk: Desk<'_>,
    book: &Book<'_>,
    name: &str,
) -> Result<(Vec<Known>, Option<Timestamp>), Refusal> {
    let account = &desk.config.accounts[name];
    let (provider, profile) = (account.provider.as_str(), account.profile.as_str());
    let mut all = Vec::new();
    let mut read_at = None;
    // Without an answer nobody knows which account the login opens, and nothing is kept either.
    let account_id = desk.store.last_account(provider, profile, desk.now)?;
    let of = account_id.as_deref().map(|account_id| Of {
        provider,
        profile,
        account_id,
    });
    let mut rates = BTreeMap::new();
    if let Some(of) = of
        && let Some(answer) = desk.store.newest_balances(of)?
    {
        read_at = Some(answer.read_at);
        for balance in answer.all {
            let rate = rate_of(desk, &balance);
            if let Some(rate) = &rate {
                rates.insert(balance.unit.clone(), rate.clone());
            }
            let history = match balance.expires {
                None => desk.store.balance_history(of, &balance.id)?,
                Some(_) => Vec::new(),
            };
            all.push(told(desk, &balance, &history, rate.as_ref()));
        }
    }
    all.extend(entered::known(desk, book, name, &rates)?);
    Ok((all, read_at))
}

/// What the servers of this account took of this unit from `from` on, by anyrig's own count: millionths of a
/// dollar, or thousandths of another unit.
pub(crate) fn used_since(
    book: &Book<'_>,
    name: &str,
    unit: &str,
    from: Timestamp,
) -> Result<u64, Refusal> {
    let its = || book.servers.iter().filter(|one| one.account == Some(name));
    if unit == USD {
        let costs = its().filter_map(|one| one.cost);
        return Ok(sum(costs.map(|cost| cost.since(from)))?.micros());
    }
    let is_it = |one: &&Money<'_>| {
        let own = one.server.own_price.as_ref();
        own.is_some_and(|own| own.unit == unit)
    };
    let all = its().filter(is_it).filter_map(|one| one.units_since(from));
    Ok(all.fold(0, u64::saturating_add))
}

/// How fast an account uses this unit, from its last 30 days.
pub(crate) fn pace(
    desk: Desk<'_>,
    book: &Book<'_>,
    name: &str,
    unit: &str,
) -> Result<Pace, Refusal> {
    let used = used_since(book, name, unit, desk.now - warn::PACE_OVER)?;
    Ok(Pace { used })
}
