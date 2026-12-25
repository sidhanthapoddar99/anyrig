//! The account and what is left on it. It is paid ahead, and at zero every rental is stopped: its timer stands
//! still and its disk bills on. So a server whose end the money does not reach has no end at all.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::{money::Usd, words::span};
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    call::{ACCOUNT, Caller},
    instance::Rental,
    money,
    refused::{Refused, unreadable},
};

const ADD: &str = "Add credit at https://cloud.vast.ai/billing/, or ask for a shorter time";

pub(crate) struct Account {
    pub(crate) id: String,
    /// Nothing when Vast.ai did not say it. Its other field, `balance`, is explained nowhere, so it never
    /// stands in.
    pub(crate) credit: Option<Usd>,
    /// It takes money from a saved card when little is left, so the credit is no limit then.
    pub(crate) refills: bool,
}

impl Caller {
    /// Only these fields are read, because the answer also holds the person's email address.
    pub(crate) async fn account(&self) -> Result<Account, Refused> {
        let answer = self.ask(ACCOUNT, "/api/v0/users/current/", None).await?;
        let id = match &answer["id"] {
            Value::Number(id) => id.to_string(),
            Value::String(id) if !id.is_empty() => id.clone(),
            _ => return Err(unreadable(ACCOUNT.what, "it does not say which account")),
        };
        Ok(Account {
            id,
            credit: money::left(&answer["credit"]),
            refills: answer["balance_threshold_enabled"] == Value::Bool(true),
        })
    }

    /// Refuses when the credit does not reach until this end, for one rental at this price and for everything
    /// else that uses it up until then. What is not anyrig's has no known end, so it counts for the whole time.
    /// One of anyrig's counts until the latest end that it was given, which stands in its label.
    /// The disks of stopped rentals are left out: they cost thousandths of a dollar in an hour, and their price
    /// is not told apart from that of their cards.
    pub(crate) async fn reaches(
        &self,
        price: Usd,
        end: Timestamp,
        others: &[Rental],
    ) -> Result<(), Failure> {
        let account = self.account().await?;
        let credit = account.credit.ok_or_else(|| {
            let why = "Vast.ai does not say how much credit is left, and without credit every rental stops \
                       before its end";
            Failure::new(FailureKind::NoAnswer, why)
        })?;
        let now = self.clock.now();
        let too_much = || {
            let why = "What the rentals at Vast.ai cost cannot be added up";
            Failure::new(FailureKind::NoAnswer, why)
        };
        let cost = |price: Usd, until: Timestamp| price.per_hour_for(until.duration_since(now));
        let mut needed = cost(price, end).ok_or_else(too_much)?;
        for one in others.iter().filter(|one| one.is_busy()) {
            let own = one.label.as_ref().map(|label| label.end);
            let until = own.filter(|own| *own > now).unwrap_or(end).min(end);
            let more = one.price.and_then(|price| cost(price, until));
            needed = more
                .and_then(|more| needed.checked_add(more))
                .ok_or_else(too_much)?;
        }
        if needed <= credit {
            return Ok(());
        }
        let refills = if account.refills {
            ". The account refills itself from a card, and anyrig does not count on that"
        } else {
            ""
        };
        let why = format!(
            "The credit at Vast.ai is {credit}, and the next {} can cost {needed} there{refills}",
            span(end.duration_since(now))
        );
        Err(Failure::new(FailureKind::NotSetUp, why).with_fix(ADD))
    }
}
