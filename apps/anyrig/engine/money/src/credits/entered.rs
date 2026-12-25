//! Credits that a person typed in, for a provider that tells none.

use std::collections::BTreeMap;

use anyrig_base::random;
use anyrig_caps::Book;
use anyrig_config::OWN_RATE;
use anyrig_store::money::{EnteredCredit, KeptAmount, USD};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    units::{self, Rate},
    words::plain,
};
use jiff::civil::Date;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Known,
    lasting::{Lasting, use_up},
    used_since,
};
use crate::{Desk, keep};

const LONGEST_NAME: usize = 100;

/// A credit as somebody typed it in. Everything is text, so that a wrong one is refused with a sentence.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewCredit {
    /// The account's name in the config.
    pub account: String,
    pub name: String,
    /// Such as `300` or `12.50`.
    pub amount: String,
    /// Dollars when it is empty.
    pub unit: String,
    /// Its last day, such as `2027-03-31`. Empty when nobody knows it.
    pub expires: String,
}

/// What a change of the entered credits did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CreditChanged {
    pub id: RecordId,
    pub account: String,
    pub name: String,
    /// False when it was removed.
    pub is_there: bool,
    /// In a sentence.
    pub says: String,
}

pub(super) fn own_rate(each: Usd) -> Rate {
    Rate {
        each,
        from: OWN_RATE.to_owned(),
        as_of: None,
    }
}

/// Keeps a credit that a person knows of. It opens no room under a cap, because a server costs the same whoever
/// pays for it.
pub fn add(desk: Desk<'_>, new: &NewCredit) -> Result<CreditChanged, Refusal> {
    let usage = |what: String, fix: &str| Err(Refusal::new(Cause::Usage, what, fix));
    let account = new.account.trim();
    if !desk.config.accounts.contains_key(account) {
        let names: Vec<_> = desk.config.accounts.keys().map(String::as_str).collect();
        return usage(
            format!("config.toml has no account called {}", plain(account)),
            &if names.is_empty() {
                "Write a table [accounts.<name>] into it first".to_owned()
            } else {
                format!("Use one of: {}", names.join(", "))
            },
        );
    }
    let name = new.name.trim();
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
        return usage(
            format!("The credit needs a name of 1 to {LONGEST_NAME} letters"),
            "Give one, such as Startup credit",
        );
    }
    let unit = match new.unit.trim() {
        "" => USD,
        unit => unit,
    };
    let amount = if unit.eq_ignore_ascii_case(USD) {
        Usd::parse(new.amount.trim()).map(|usd| KeptAmount::Micros(usd.micros()))
    } else {
        units::parse(new.amount.trim()).map(KeptAmount::Thousandths)
    };
    let unit = match units::NAMES
        .iter()
        .find(|its| its.eq_ignore_ascii_case(unit))
    {
        Some(unit) => *unit,
        None if unit.eq_ignore_ascii_case(USD) => USD,
        None => {
            return usage(
                format!("There is no unit called {}", plain(unit)),
                &format!("Use one of: {USD}, {}", units::NAMES.join(", ")),
            );
        }
    };
    let Some(amount) =
        amount.filter(|its| !matches!(its, KeptAmount::Micros(0) | KeptAmount::Thousandths(0)))
    else {
        return usage(
            format!("“{}” is no amount of a credit", plain(&new.amount)),
            "Give a number above 0, such as 300 or 12.50",
        );
    };
    let expires_on = match new.expires.trim() {
        "" => None,
        text => match text.parse::<Date>() {
            Ok(day) => Some(day),
            Err(_) => {
                return usage(
                    format!("“{}” is no day", plain(text)),
                    "Write it such as 2027-03-31, or leave it out when nobody knows it",
                );
            }
        },
    };
    let today = desk.now.to_zoned_datetime(desk.zone.clone()).date();
    if let Some(day) = expires_on.filter(|day| *day < today) {
        return usage(
            format!("{day} has passed, so nothing of this credit is left"),
            "Give its last day, or leave it out when nobody knows it",
        );
    }
    let credit = EnteredCredit {
        id: random::record_id(desk.now)?,
        account: account.to_owned(),
        name: plain(name),
        unit: unit.to_owned(),
        amount,
        expires_on,
        entered_at: desk.now,
        removed_at: None,
    };
    desk.store.write(|write| write.enter_credit(&credit))?;
    let shown = keep::shown(&credit.amount, unit, None).short();
    Ok(CreditChanged {
        says: format!(
            "{} of {shown} on account {} is kept as {}",
            credit.name, credit.account, credit.id
        ),
        id: credit.id,
        account: credit.account,
        name: credit.name,
        is_there: true,
    })
}

/// Hides a credit that a person typed in. The row stays, because a past month still refers to it.
pub fn remove(desk: Desk<'_>, id: &str) -> Result<CreditChanged, Refusal> {
    let missing = || {
        Refusal::new(
            Cause::NotFound,
            format!("Nobody entered a credit with the ID {}", plain(id)),
            "See the IDs: anyrig credits",
        )
    };
    let credits = desk.store.credits_entered()?;
    let credit = credits
        .into_iter()
        .find(|credit| credit.id.as_str() == id.trim())
        .ok_or_else(missing)?;
    if !desk
        .store
        .write(|write| write.remove_credit(&credit.id, desk.now))?
    {
        return Err(missing());
    }
    Ok(CreditChanged {
        says: format!("{} on account {} is removed", credit.name, credit.account),
        id: credit.id,
        account: credit.account,
        name: credit.name,
        is_there: false,
    })
}

/// The credits that were typed in for this account. What is left of them is without what anyrig itself counted on that
/// account since. Other things on the account use them too, so that is the most there can be.
pub(super) fn known(
    desk: Desk<'_>,
    book: &Book<'_>,
    name: &str,
    rates: &BTreeMap<String, Rate>,
) -> Result<Vec<Known>, Refusal> {
    let mut credits = Vec::new();
    for credit in desk.store.credits_entered()? {
        if credit.account == name {
            credits.push(Lasting::of(desk, credit)?);
        }
    }
    use_up(&mut credits, |unit, from| {
        used_since(book, name, unit, from)
    })?;
    let there = credits.iter().filter(|one| one.credit.removed_at.is_none());
    let known = there.map(|one| {
        let unit = &one.credit.unit;
        let own = desk.config.rates.of(unit).map(own_rate);
        one.known(desk, own.or_else(|| rates.get(unit).cloned()).as_ref())
    });
    Ok(known.collect())
}
