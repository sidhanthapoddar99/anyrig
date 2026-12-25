//! Asking one account about money. Only a person or a program that said so brings anybody here: no timer
//! does, and no page that opens asks for what costs money.

use std::time::Duration;

use anyrig_base::{clock::Clock, home::Home, lock::Lock};
use anyrig_provider_contract::{Billing, Provider};
use anyrig_store::{
    Store,
    money::{KeptBalances, KeptBill, KeptQuestion, Of},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use jiff::Timestamp;

use crate::{Month, fresh, keep};

/// How long to wait for another anyrig that asks the same. Its answer is then used, and nobody pays twice.
const PATIENCE: Duration = Duration::from_secs(60);

/// Whether an answer that is kept already is enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Only what is not kept, or is too old, is asked for.
    IfOld,
    /// The person said to ask again.
    Again,
}

/// One account to ask.
pub struct Ask<'a> {
    pub home: &'a Home,
    pub provider: &'a dyn Provider,
    /// The login's name, as it stands in the config and in the records.
    pub profile: &'a str,
    /// When somebody said to ask.
    pub began: Timestamp,
    /// It dates each answer when it is there. By the time of the question it would look older than another
    /// question that waited for it, and that one would pay again.
    pub clock: &'a dyn Clock,
    pub how: How,
}

/// The provider's side of money, or why it has none.
pub fn billing(provider: &dyn Provider) -> Result<&dyn Billing, Refusal> {
    provider
        .billing()
        .ok_or_else(|| provider.cannot("show its bill").into())
}

impl Ask<'_> {
    /// Asks for the bill of this month and keeps it, unless a fresh one is there. A provider that charges for the
    /// question is asked by one program at a time, and the next one then finds the answer. The question itself is
    /// written down before it goes out, because it costs also when its answer is lost.
    pub async fn bill(&self, month: Month) -> Result<(), Refusal> {
        let billing = billing(self.provider)?;
        let _lock = self.lock().await?;
        let account_id = self.account().await?;
        let of = self.of(&account_id);
        let store = Store::open(self.home)?;
        let kept = store.newest_bill(of, &month.to_string())?;
        if kept.is_some_and(|kept| self.is_enough(&kept)) {
            return Ok(());
        }
        let question = KeptQuestion {
            month: month.to_string(),
            asked_at: self.clock.now(),
            cost: billing.price_of_asking(),
        };
        store.write(|write| write.keep_question(of, &question))?;
        // Nothing else waits for the database while the provider works on its answer.
        drop(store);
        let bill = billing.bill(month.first(), month.next()?).await?;
        let kept = keep::bill(bill, month, billing.zone(), self.clock.now())?;
        Store::open(self.home)?.write(|write| write.keep_bill(of, &kept))
    }

    /// Asks what the account has left, and keeps it, unless a fresh answer is there. No provider charges for
    /// that.
    pub async fn balances(&self) -> Result<(), Refusal> {
        let billing = billing(self.provider)?;
        let _lock = self.lock().await?;
        let account_id = self.account().await?;
        let of = self.of(&account_id);
        let kept = Store::open(self.home)?.newest_balances(of)?;
        let now = self.clock.now();
        if self.how == How::IfOld && kept.is_some_and(|its| fresh::balance(its.read_at, now)) {
            return Ok(());
        }
        let all = billing.balances().await?;
        let answer = KeptBalances {
            read_at: self.clock.now(),
            all: all.into_iter().map(keep::balance).collect(),
        };
        Store::open(self.home)?.write(|write| write.keep_balances(of, &answer))
    }

    fn of<'b>(&'b self, account_id: &'b str) -> Of<'b> {
        Of {
            provider: self.provider.name(),
            profile: self.profile,
            account_id,
        }
    }

    /// Whoever says "ask again" still gets the answer that another program brought since then, while this one
    /// waited for it.
    fn is_enough(&self, kept: &KeptBill) -> bool {
        let now = self.clock.now();
        match self.how {
            How::IfOld => fresh::bill(kept.read_at, kept.is_final, now),
            How::Again => (self.began..=now).contains(&kept.read_at),
        }
    }

    async fn lock(&self) -> Result<Lock, Refusal> {
        let path = self
            .home
            .lock(&lock_name(self.provider.name(), self.profile));
        Lock::wait_for(&path, PATIENCE).await?.ok_or_else(|| {
            Refusal::new(
                Cause::Busy,
                "Another anyrig is asking the same account about money",
                "Wait for it to finish, then ask again",
            )
        })
    }

    /// The account that the login opens now. It refuses when every server that this login ever started here lives in
    /// other accounts, because a bill or a balance of this one would then be held against somebody else's servers.
    async fn account(&self) -> Result<String, Refusal> {
        let account_id = self.provider.account_id().await?;
        let records = Store::open(self.home)?.list(false)?;
        let its = records
            .sound
            .iter()
            .filter(|record| record.server().is_some());
        let its = its.map(|record| &record.account);
        let mut its = its
            .filter(|its| {
                (its.provider.as_str(), its.profile.as_str())
                    == (self.provider.name(), self.profile)
            })
            .peekable();
        let Some(first) = its.peek().map(|its| its.account_id.clone()) else {
            return Ok(account_id);
        };
        if its.any(|its| its.account_id == account_id) {
            return Ok(account_id);
        }
        Err(Refusal::new(
            Cause::NotOurs,
            format!(
                "The login opens account {account_id} now, and the servers of this profile are in account {first}"
            ),
            "Point the profile back at that account, then ask again",
        ))
    }
}

/// What the question about one month's bill costs at this provider.
pub fn price_of_asking(provider: &dyn Provider) -> Result<Usd, Refusal> {
    Ok(billing(provider)?.price_of_asking())
}

/// A profile can be called anything, and a file cannot. Two profiles never share a lock, because each sign that
/// may not stand in a name is written as its number.
fn lock_name(provider: &str, profile: &str) -> String {
    let safe = |text: &str| -> String {
        let one = |c: char| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => c.to_string(),
            c => format!("_{:x}_", u32::from(c)),
        };
        text.chars().map(one).collect()
    };
    format!("money-{}-{}", safe(provider), safe(profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_profile_leaves_the_folder_of_the_locks() {
        assert_eq!(lock_name("aws", "work"), "money-aws-work");
        let odd = lock_name("aws", "../work me");
        assert!(!odd.contains(['/', '.', ' ']), "{odd}");
        assert_ne!(lock_name("aws", "a b"), lock_name("aws", "a_b"));
    }
}
