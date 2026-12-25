//! What the accounts have left that is lost when nobody spends it in time.

use std::time::Duration;

use anyrig_caps::{Book, sum};
use anyrig_catalog::choosing::Credit;
use anyrig_provider_contract::Balance;
use anyrig_types::{cause::Refusal, money::Usd};

use crate::{
    Engine,
    ask::{Ask, at_once},
    lists::{Around, Asking, Named},
    run,
};

/// A choice does not wait long for this. Without an answer it goes by the price.
const LIMIT: Duration = Duration::from_secs(10);

/// The credits of these accounts, and what a person should know of those that could not be read.
///
/// A provider that takes money for the question is not asked, because a look may cost nothing. The money that the
/// open servers of an account have set aside is taken off each credit first, because two jobs would otherwise
/// spend it twice.
pub(super) fn of(
    engine: &Engine,
    around: &Around<'_>,
    accounts: &[Named],
) -> Result<(Vec<Credit>, Vec<String>), Refusal> {
    let mut notes = Vec::new();
    if around.asking == Asking::Never {
        notes.push("Credits are not counted, because nobody was asked.".to_owned());
        return Ok((Vec::new(), notes));
    }
    let (mut asked, mut asks) = (Vec::new(), Vec::new());
    for named in accounts {
        let (name, account) = named;
        let Ok(provider) = engine.provider(&account.provider, &account.profile) else {
            continue;
        };
        let Some(price) = provider.billing().map(|its| its.price_of_asking()) else {
            continue;
        };
        if price > Usd::ZERO {
            notes.push(format!(
                "What {name} has left is not counted, because the question alone costs {price}."
            ));
            continue;
        }
        let ask: Ask<Vec<Balance>> = Box::new(move || {
            run(async {
                match provider.billing() {
                    Some(billing) => Ok(billing.balances().await?),
                    None => Ok(Vec::new()),
                }
            })
        });
        asks.push((format!("The provider of account {name}"), ask));
        asked.push(name);
    }
    if asks.is_empty() {
        return Ok((Vec::new(), notes));
    }
    let records = engine.store.list(false)?;
    let zone = engine.times().zone;
    let book = Book::open(&records, &[], &engine.config, engine.now(), &zone)?;
    let mut credits = Vec::new();
    for (name, answer) in asked.into_iter().zip(at_once(asks, LIMIT)) {
        let balances = match answer {
            Ok(balances) => balances,
            Err(why) => {
                notes.push(format!(
                    "What {name} has left is not known: {}",
                    why.message
                ));
                continue;
            }
        };
        let its = book.servers.iter().filter(|one| one.account == Some(name));
        let reserved = sum(its.filter_map(|one| one.still_reserved))?;
        credits.extend(
            balances
                .iter()
                .filter_map(|one| credit(name, one, reserved)),
        );
    }
    Ok((credits, notes))
}

/// The balance as a credit, when it surely pays for a server and is lost after a day that the provider names.
/// Every other balance is plain money, and then the lowest price decides.
fn credit(account: &str, balance: &Balance, reserved: Usd) -> Option<Credit> {
    // It pays only for some things, in words that nobody here can read.
    if !balance.only_for.is_empty() {
        return None;
    }
    Some(Credit {
        account: account.to_owned(),
        id: balance.id.clone(),
        // A unit that nobody knows the worth of is no dollar.
        left: balance.left.in_dollars()?.less(reserved),
        expires: balance.expires?,
    })
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::Amount;
    use jiff::Timestamp;

    use super::*;

    const fn usd(dollars: u64) -> Usd {
        Usd::from_micros(dollars * 1_000_000)
    }

    #[test]
    fn a_credit_is_only_what_surely_pays_for_a_server_and_is_lost_after_a_day() {
        let day: Timestamp = "2027-01-31T00:00:00Z".parse().expect("a time");
        let balance = Balance {
            id: "c".to_owned(),
            name: "A credit".to_owned(),
            left: Amount::Usd(usd(50)),
            first: None,
            only_for: Vec::new(),
            per_hour: None,
            expires: Some(day),
            as_of: Timestamp::UNIX_EPOCH,
        };
        // What open servers have set aside is spent already.
        let left = credit("a", &balance, usd(40)).expect("a credit").left;
        assert_eq!(left, usd(10));
        let units = Amount::Units {
            name: "units".to_owned(),
            thousandths: 9_000_000,
            worth: None,
        };
        for other in [
            Balance {
                left: units,
                ..balance.clone()
            },
            Balance {
                only_for: vec!["Storage".to_owned()],
                ..balance.clone()
            },
            Balance {
                expires: None,
                ..balance.clone()
            },
        ] {
            assert_eq!(credit("a", &other, Usd::ZERO), None, "{other:?}");
        }
    }
}
