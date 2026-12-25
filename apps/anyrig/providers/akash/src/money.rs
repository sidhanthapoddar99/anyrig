//! What the account can spend. It is asked for each time and never kept, and what cannot be read is an error:
//! never a zero, and never "enough".

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::money::Usd;
use serde::Deserialize;

use crate::{
    console::{
        call::{Caller, Data},
        paths,
        refused::{ADD_CREDITS, Refused, unreadable},
    },
    offer::price::{COIN, Coins, dollars},
    seen::ids::Dseq,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Coin {
    pub(crate) denom: String,
    pub(crate) amount: String,
}

/// The numbers by which the Console pays a deployment. They are its own, so they are read and never written
/// down here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Funding {
    pub(crate) default_deposit_usd: f64,
    /// What automatic funding leaves untouched, so it cannot be spent on a server that runs.
    pub(crate) balance_headroom_usd: f64,
}

impl Funding {
    pub(crate) fn dollars(number: f64, name: &str) -> Result<Usd, Failure> {
        if number == 0.0 {
            return Ok(Usd::ZERO);
        }
        let micros = dollars(number);
        micros
            .map(Usd::from_micros)
            .ok_or_else(|| unreadable(paths::FUNDING, format!("{name} is {number}")))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Wallet {
    deployment_grants: Vec<Coin>,
    active_deployments: Vec<Held>,
}

#[derive(Debug, Deserialize)]
struct Held {
    dseq: Dseq,
    escrow: Escrow,
}

#[derive(Debug, Deserialize)]
struct Escrow {
    funds: Vec<Coin>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    auto_reload_enabled: bool,
}

/// The sum of a list of amounts, which holds one entry for each coin. Any other coin is left out and never
/// turned into dollars.
fn sum(coins: &[Coin], read: impl Fn(&str) -> Option<Coins>) -> Result<Coins, Failure> {
    let mut all = Coins::default();
    for coin in coins.iter().filter(|coin| coin.denom == COIN) {
        let amount = read(&coin.amount)
            .ok_or_else(|| unreadable("an amount", format!("{:?} is no amount", coin.amount)))?;
        all = all.and(amount);
    }
    Ok(all)
}

/// What was paid, rounded up. Another coin in it is an error, because the sum would then be too low.
pub(crate) fn paid(coins: &[Coin]) -> Result<Usd, Failure> {
    if let Some(other) = coins.iter().find(|coin| {
        coin.denom != COIN && Coins::spent(&coin.amount).is_none_or(|amount| !amount.is_zero())
    }) {
        let why = format!(
            "it was paid in {:?}, and only {COIN} is counted",
            other.denom
        );
        return Err(unreadable("what was spent", why));
    }
    let all = sum(coins, Coins::spent)?;
    all.dollars_up()
        .ok_or_else(|| unreadable("what was spent", "it is too large"))
}

fn fitting(amount: Option<Usd>) -> Result<Usd, Failure> {
    amount.ok_or_else(|| unreadable(paths::BALANCES, "an amount is too large"))
}

impl Wallet {
    /// What can still be spent.
    pub(crate) fn free(&self) -> Result<Usd, Failure> {
        fitting(sum(&self.deployment_grants, Coins::left)?.dollars_down())
    }

    /// What the deployments that run hold, and which these are. It comes back when they close, less what they
    /// used since.
    pub(crate) fn held(&self) -> Result<(Usd, Vec<String>), Failure> {
        let (mut all, mut whose) = (Coins::default(), Vec::new());
        for one in &self.active_deployments {
            all = all.and(sum(&one.escrow.funds, Coins::left)?);
            whose.push(format!("deployment {}", one.dseq));
        }
        Ok((fitting(all.dollars_down())?, whose))
    }

    /// The coins that are there and are not counted, because nobody says here what one is worth.
    pub(crate) fn not_counted(&self) -> Result<Vec<(String, Coins)>, Failure> {
        let others = self
            .deployment_grants
            .iter()
            .filter(|coin| coin.denom != COIN);
        others
            .map(|coin| {
                let amount = Coins::left(&coin.amount).ok_or_else(|| {
                    unreadable("an amount", format!("{:?} is no amount", coin.amount))
                })?;
                Ok((coin.denom.clone(), amount))
            })
            .collect()
    }
}

impl Caller {
    pub(crate) async fn funding(&self) -> Result<Funding, Refused> {
        let said: Data<Funding> = self.ask_openly(paths::FUNDING, None).await?;
        Ok(said.data)
    }

    pub(crate) async fn wallet(&self) -> Result<Wallet, Refused> {
        self.ask(paths::BALANCES).await
    }

    /// Whether the account's card is charged by itself, so that the balance is no limit any more.
    pub(crate) async fn tops_up_by_itself(&self) -> Result<bool, Refused> {
        match self.ask::<Settings>(paths::WALLET).await {
            Ok(settings) => Ok(settings.auto_reload_enabled),
            // Nobody ever set it, so it is off.
            Err(why) if why.status == Some(404) => Ok(false),
            Err(why) => Err(why),
        }
    }

    /// Refuses a start that the credits do not pay to its end. The Console would take it, and close the server
    /// in the middle of the work.
    pub(crate) async fn can_pay(&self, most: Usd) -> Result<(), Failure> {
        let (funding, wallet) = tokio::try_join!(self.funding(), self.wallet())?;
        let headroom = Funding::dollars(funding.balance_headroom_usd, "balanceHeadroomUsd")?;
        let deposit = Funding::dollars(funding.default_deposit_usd, "defaultDepositUsd")?;
        let needed = most.max(deposit).checked_add(headroom);
        let needed = needed.ok_or_else(|| unreadable(paths::FUNDING, "it is too large"))?;
        let free = wallet.free()?;
        if free >= needed {
            return Ok(());
        }
        Err(Failure::new(
            FailureKind::NotSetUp,
            format!(
                "The Akash account has {free} to spend, and this server needs {needed}: {most} for its whole \
                 time, and {headroom} that the Console never touches"
            ),
        )
        .with_fix(ADD_CREDITS))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn wallet(grants: serde_json::Value) -> Wallet {
        serde_json::from_value(json!({
            "balances": [{ "denom": "uact", "amount": "999000000" }],
            "deploymentGrants": grants,
            "activeDeployments": [
                { "dseq": "30111000", "escrow": { "funds": [{ "denom": "uact", "amount": "500000.5" }], "settledAt": 1 } },
            ],
        }))
        .expect("an answer")
    }

    #[test]
    fn only_what_can_be_spent_counts_and_a_broken_number_is_an_error() {
        let whole = wallet(json!([{ "denom": "uact", "amount": "12500000.9" }]));
        assert_eq!(whole.free(), Ok(Usd::from_micros(12_500_000)));
        assert_eq!(whole.held().expect("held").0, Usd::from_micros(500_000));
        assert_eq!(wallet(json!([])).free(), Ok(Usd::ZERO));
        let other = wallet(json!([{ "denom": "uakt", "amount": "5000000" }]));
        assert_eq!(other.free(), Ok(Usd::ZERO));
        let others = other.not_counted().expect("the others");
        assert_eq!(others, [("uakt".to_owned(), Coins::whole(5_000_000))]);
        let broken = wallet(json!([{ "denom": "uact", "amount": "many" }]));
        broken.free().expect_err("a broken number");
    }

    #[test]
    fn what_was_paid_in_another_coin_is_never_nothing() {
        let coin = |denom: &str, amount: &str| Coin {
            denom: denom.to_owned(),
            amount: amount.to_owned(),
        };
        assert_eq!(paid(&[coin("uact", "10.1")]), Ok(Usd::from_micros(11)));
        assert_eq!(
            paid(&[coin("uact", "10"), coin("uakt", "0")]),
            Ok(Usd::from_micros(10))
        );
        paid(&[coin("uakt", "10")]).expect_err("another coin");
        paid(&[coin("uact", "?")]).expect_err("no number");
    }
}
