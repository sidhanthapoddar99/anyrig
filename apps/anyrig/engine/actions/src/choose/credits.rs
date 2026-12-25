//! What the accounts have left that is lost when nobody spends it in time.

use std::time::Duration;

use anyrig_caps::{Book, sum};
use anyrig_catalog::choosing::Credit;
use anyrig_money::{CreditState, CreditView, fetch::How};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};

use crate::{
    Engine,
    lists::{Asking, Named},
    money,
};

/// A choice does not wait long for this. Without an answer it goes by the price.
const LIMIT: Duration = Duration::from_secs(10);

/// The credits of the accounts, and what a person should know of those that could not be read.
#[derive(Default)]
pub(super) struct Known {
    pub(super) credits: Vec<Credit>,
    pub(super) notes: Vec<String>,
    /// The IDs of those that may have less than it seems.
    pub(super) unsure: Vec<String>,
}

/// It shows the same credits as the page for them: what the providers told, asked again only when that is old, and
/// what a person typed in. No provider takes money for that question. The money that the open servers of an account
/// have set aside is taken off each credit first, because two jobs would otherwise spend it twice.
pub(super) fn of(engine: &Engine, asking: Asking, accounts: &[Named]) -> Result<Known, Refusal> {
    let mut known = Known::default();
    let how = match asking {
        Asking::Never => None,
        Asking::WhenOld | Asking::Now => Some(How::IfOld),
        Asking::Always => Some(How::Again),
    };
    let is_meant = |name: &str| accounts.iter().any(|(its, _)| its == name);
    if accounts.is_empty() {
        return Ok(known);
    }
    let (providers, home, config) = (engine.providers, &engine.home, &engine.config);
    let all = money::credits_of(providers, home, config, how, LIMIT, is_meant)?;
    let records = engine.store.list(false)?;
    let zone = engine.times().zone;
    let book = Book::open(&records, &[], config, engine.now(), &zone)?;
    for of in all.accounts.iter().filter(|one| is_meant(&one.account)) {
        let name = &of.account;
        if let Some(why) = &of.problem
            && why.cause != Cause::Unsupported
        {
            known.notes.push(format!(
                "What {name} has left may have changed: {}",
                why.message
            ));
        }
        let its = book.servers.iter().filter(|one| one.account == Some(name));
        let reserved = sum(its.filter_map(|one| one.still_reserved))?;
        for one in &of.credits {
            let Some(credit) = credit(name, one, reserved) else {
                continue;
            };
            if one.at_most {
                known.unsure.push(credit.id.clone());
            }
            known.credits.push(credit);
        }
    }
    Ok(known)
}

/// The part of it that is lost first, when it surely pays for a server and somebody said on which day it is lost.
/// Every other balance is plain money, and then the lowest price decides.
fn credit(account: &str, one: &CreditView, reserved: Usd) -> Option<Credit> {
    // It pays only for some things, in words that nobody here can read, or its day was only worked out.
    if one.state != CreditState::Live || !one.only_for.is_empty() || one.is_about {
        return None;
    }
    let left = one.expiring.as_ref().unwrap_or(&one.left);
    Some(Credit {
        account: account.to_owned(),
        id: one.id.clone(),
        // A unit that nobody knows the worth of is no dollar.
        left: left.in_dollars()?.less(reserved),
        expires: one.expires?,
    })
}

#[cfg(test)]
mod tests {
    use anyrig_money::{Shown, Source};
    use jiff::Timestamp;

    use super::*;

    const fn usd(dollars: u64) -> Usd {
        Usd::from_micros(dollars * 1_000_000)
    }

    #[test]
    fn a_credit_is_only_what_surely_pays_for_a_server_and_is_lost_after_a_day() {
        let day: Timestamp = "2027-01-31T00:00:00Z".parse().expect("a time");
        let one = CreditView {
            id: "c".to_owned(),
            name: "A credit".to_owned(),
            source: Source::Provider,
            state: CreditState::Live,
            left: Shown::dollars(usd(50)),
            at_most: false,
            first: None,
            per_hour: None,
            lasts_seconds: None,
            expires: Some(day),
            expires_on: None,
            is_about: false,
            expires_text: String::new(),
            expiring: None,
            days_left: None,
            only_for: Vec::new(),
        };
        // What open servers have set aside is spent already.
        let left = credit("a", &one, usd(40)).expect("a credit").left;
        assert_eq!(left, usd(10));
        let part = CreditView {
            expiring: Some(Shown::dollars(usd(20))),
            ..one.clone()
        };
        let left = credit("a", &part, usd(5)).expect("a credit").left;
        assert_eq!(left, usd(15), "only what is lost on that day");
        for other in [
            CreditView {
                left: Shown::units("units", 9_000_000, None),
                ..one.clone()
            },
            CreditView {
                only_for: vec!["Storage".to_owned()],
                ..one.clone()
            },
            CreditView {
                expires: None,
                ..one.clone()
            },
            CreditView {
                is_about: true,
                ..one.clone()
            },
            CreditView {
                state: CreditState::Expired,
                ..one.clone()
            },
        ] {
            assert_eq!(credit("a", &other, Usd::ZERO), None, "{other:?}");
        }
    }
}
