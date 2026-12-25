//! What the fake cloud says about money.

use anyrig_provider_contract::{Amount, Balance, Bill, Billing, Failure};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};

use crate::{Fake, PRICE_OF_ASKING, cloud::Cloud, trouble::Operation, types};

impl Cloud {
    /// Dollars with a last day, compute units that something is taken from, and a token whose worth nobody
    /// knows.
    fn balances(&self) -> Vec<Balance> {
        let plain = |id: &str, name: &str, left: Amount| Balance {
            id: id.to_owned(),
            name: name.to_owned(),
            left,
            first: None,
            only_for: Vec::new(),
            per_hour: None,
            expires: None,
            as_of: self.now,
        };
        let running = self.running_types();
        let per_hour = running
            .iter()
            .map(|its| types::price(its).micros())
            .sum::<u64>();
        let mut all = vec![Balance {
            first: Some(Amount::Usd(Usd::from_micros(
                self.purse.credit.micros().max(100_000_000),
            ))),
            expires: self.purse.credit_expires,
            only_for: vec!["fake servers".to_owned()],
            ..plain("credit-1", "Startup credit", Amount::Usd(self.purse.credit))
        }];
        if let Some(left) = self.purse.units {
            all.push(Balance {
                per_hour: Some(self.in_units(per_hour)),
                ..plain("units", "Compute units", self.units(left))
            });
        }
        all.push(plain(
            "wallet",
            "Wallet",
            Amount::Units {
                name: "AKT".to_owned(),
                thousandths: 40_000,
                worth: None,
            },
        ));
        all
    }
}

impl Fake {
    /// From now on the account has a credit of this much, with this last moment.
    pub fn give_credit(&self, left: Usd, expires: Option<Timestamp>) {
        self.with(|cloud| {
            cloud.purse.credit = left;
            cloud.purse.credit_expires = expires;
        });
    }

    /// From now on it is paid in units, and so many are left, in thousandths.
    pub fn pay_in_units(&self, left: u64) {
        self.with(|cloud| cloud.purse.units = Some(left));
    }

    /// How often anyrig asked for a bill. Each question costs money.
    pub fn bill_questions(&self) -> usize {
        self.with(|cloud| cloud.purse.bill_questions)
    }

    /// Somebody keeps a snapshot of this size, and the fake says no price of it.
    pub fn keep_snapshot(&self, bytes: u64) -> String {
        self.with(|cloud| cloud.keep_snapshot(bytes))
    }
}

#[async_trait]
impl Billing for Fake {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        self.call(Operation::Balances, |cloud, _| cloud.balances())
            .await
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        // Asking costs, whatever comes of it.
        self.with(|cloud| cloud.purse.bill_questions += 1);
        self.call(Operation::Bill, |cloud, trouble| {
            cloud.bill_for(from, until, trouble)
        })
        .await
    }

    fn price_of_asking(&self) -> Usd {
        PRICE_OF_ASKING
    }
}
