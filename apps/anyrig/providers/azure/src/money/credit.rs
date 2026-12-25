//! What is left of the account's credit.

use std::cmp::Reverse;

use anyrig_provider_contract::{Amount, Balance, Failure, FailureKind};
use anyrig_types::money::Usd;
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    call::Caller,
    refused::{Refused, unreadable},
    value::{at, encode, needed, text},
};

/// The only kind of contract whose credit Azure tells.
const TELLS: &str = "MicrosoftCustomerAgreement";

impl Caller {
    /// The credits of every billing profile that this login may see.
    pub(super) async fn credits(&self) -> Result<Vec<Balance>, Failure> {
        let path = "/providers/Microsoft.Billing/billingAccounts?$expand=billingProfiles&api-version=2019-10-01-preview";
        let what = "show the billing accounts";
        let accounts = self.all(path, what).await.map_err(does_not_say)?;
        let telling: Vec<_> = accounts
            .iter()
            .filter(|account| text(account, "properties/agreementType") == Some(TELLS))
            .collect();
        if telling.is_empty() {
            let kinds: Vec<_> = accounts
                .iter()
                .filter_map(|account| text(account, "properties/agreementType"))
                .collect();
            let kinds = if kinds.is_empty() {
                "this login sees no contract".to_owned()
            } else {
                format!("this one is {}", kinds.join(", "))
            };
            let why = format!(
                "Azure does not say what credit is left: it tells that only for a Microsoft Customer Agreement, \
                 and {kinds}"
            );
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Read it in the Azure portal, under Credits"));
        }
        let mut all = Vec::new();
        for account in telling {
            for profile in profiles(account)? {
                all.extend(self.lots(needed(profile, "id", what)?).await?);
            }
        }
        Ok(all)
    }

    /// The credits of one billing profile. One that is over or has not begun is no money.
    async fn lots(&self, profile: &str) -> Result<Vec<Balance>, Failure> {
        let what = "show the credits";
        let is_path = profile.starts_with("/providers/Microsoft.Billing/billingAccounts/")
            && !profile.contains(['?', '#']);
        if !is_path {
            return Err(unreadable(what, "a billing profile has a broken ID").into());
        }
        // Its ID holds letters such as `:`, and the `/` between its parts stay.
        let words: Vec<_> = profile.split('/').map(encode).collect();
        let of = |name: &str| {
            let profile = words.join("/");
            format!("{profile}/providers/Microsoft.Consumption/{name}?api-version=2024-08-01")
        };
        let now = self.clock.now();
        let mut all = Vec::new();
        for lot in self.all(&of("lots"), what).await.map_err(does_not_say)? {
            all.extend(balance(&lot, now)?);
        }
        if !all.is_empty() {
            let said = self.get(&of("credits/balanceSummary"), what).await;
            use_up(&mut all, &said.map_err(does_not_say)?.body)?;
        }
        Ok(all)
    }
}

/// The billing profiles of one contract. Each contract has one at least, so a login that is shown none, or only
/// some of them, cannot tell what credit there is.
fn profiles(account: &Value) -> Result<&[Value], Failure> {
    let said = at(account, "properties/billingProfiles").unwrap_or(&Value::Null);
    let all = said.get("value").unwrap_or(said).as_array();
    let has_more = said.get("hasMoreResults").and_then(Value::as_bool) == Some(true);
    match all {
        Some(all) if !all.is_empty() && !has_more => Ok(all),
        _ => Err(no_right(
            "this login does not see every billing profile of the contract",
        )),
    }
}

/// Takes off what was used since the last bill, which a credit does not show itself. Azure says what is left only
/// for all of them together. Here the one that ends first is used up first, and the sum is right in any case.
fn use_up(credits: &mut [Balance], summary: &Value) -> Result<(), Refused> {
    let what = "show what is used of the credits";
    let left = at(summary, "properties/balanceSummary/estimatedBalance").and_then(|left| {
        let number = left.get("value").and_then(Value::as_f64)?;
        money(number.max(0.0), text(left, "currency")?)
    });
    let mut left = left.ok_or_else(|| unreadable(what, "it does not say what is left"))?;
    credits.sort_by_key(|credit| Reverse(credit.expires.unwrap_or(Timestamp::MAX)));
    for credit in credits {
        match (&mut credit.left, &mut left) {
            (Amount::Usd(its), Amount::Usd(left)) => {
                *its = (*its).min(*left);
                *left = left.less(*its);
            }
            (
                Amount::Units {
                    name, thousandths, ..
                },
                Amount::Units {
                    name: currency,
                    thousandths: left,
                    ..
                },
            ) if name == currency => {
                *thousandths = (*thousandths).min(*left);
                *left -= *thousandths;
            }
            _ => return Err(unreadable(what, "it is in another currency than a credit")),
        }
    }
    Ok(())
}

/// One credit, or `None` when it cannot pay for anything now.
fn balance(lot: &Value, now: Timestamp) -> Result<Option<Balance>, Refused> {
    let what = "show the credits";
    let moment = |path: &str| {
        let text = text(lot, path)?;
        let day = || {
            let day: jiff::civil::DateTime = text.parse().ok()?;
            jiff::tz::TimeZone::UTC.to_timestamp(day).ok()
        };
        text.parse().ok().or_else(day)
    };
    let ends: Option<Timestamp> = moment("properties/expirationDate");
    let is_over = ends.is_some_and(|ends| ends <= now);
    let is_later = moment("properties/startDate").is_some_and(|start: Timestamp| start > now);
    let is_active = text(lot, "properties/status").is_none_or(|status| status == "Active");
    if is_over || is_later || !is_active {
        return Ok(None);
    }
    let amount = |path: &str| {
        let of = at(lot, path)?;
        let number = of.get("value").and_then(Value::as_f64)?;
        Some(money(number, text(of, "currency")?))
    };
    let left = amount("properties/closedBalance").flatten();
    let name = text(lot, "properties/source").unwrap_or("credit");
    Ok(Some(Balance {
        id: needed(lot, "id", what)?.to_owned(),
        name: name.to_owned(),
        left: left.ok_or_else(|| unreadable(what, "a credit does not say what is left of it"))?,
        first: amount("properties/originalAmount").flatten(),
        only_for: Vec::new(),
        per_hour: None,
        expires: ends,
        as_of: now,
    }))
}

/// An amount of money. Another one than dollars has no worth here, because nobody named a rate.
fn money(number: f64, currency: &str) -> Option<Amount> {
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    if currency == "USD" {
        // What is left is rounded down, so nobody counts on more than there is.
        let micros = (number * 1_000_000.0).floor() as u64;
        return Some(Amount::Usd(Usd::from_micros(micros)));
    }
    Some(Amount::Units {
        name: currency.to_owned(),
        thousandths: (number * 1000.0).floor() as u64,
        worth: None,
    })
}

/// A login without the right sees no credit. That is not the same as having none.
fn does_not_say(refused: Refused) -> Failure {
    let failure = Failure::from(refused);
    if failure.kind != FailureKind::NotAllowed {
        return failure;
    }
    no_right(&failure.message)
}

fn no_right(why: &str) -> Failure {
    let why = format!("Azure does not say what credit is left: {why}");
    Failure::new(FailureKind::NotAllowed, why).with_fix(
        "Give the login the role Billing profile reader. A role on the subscription is not enough for that",
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_credit_in_euros_has_no_worth_in_dollars() {
        let left = money(100.0, "EUR").expect("an amount");
        assert_eq!(left.in_dollars(), None);
    }

    #[test]
    fn a_login_that_sees_no_billing_profile_does_not_see_no_credit() {
        let one = json!([{ "id": "/a" }]);
        for (said, is_whole) in [
            (one.clone(), true),
            (json!({ "value": one, "hasMoreResults": false }), true),
            (json!({ "value": one, "hasMoreResults": true }), false),
            (json!({ "value": [] }), false),
            (Value::Null, false),
        ] {
            let account = json!({ "properties": { "billingProfiles": said } });
            assert_eq!(profiles(&account).is_ok(), is_whole, "{account}");
        }
        assert!(profiles(&json!({ "properties": {} })).is_err());
    }

    #[test]
    fn a_credit_that_is_over_is_no_money() {
        let now = "2026-06-01T00:00:00Z".parse().expect("a time");
        let lot = |ends: &str| {
            json!({ "id": "/a", "properties": {
                "closedBalance": { "currency": "USD", "value": 90.5 },
                "startDate": "2026-01-01T00:00:00Z", "expirationDate": ends,
            } })
        };
        let left = balance(&lot("2026-12-31T00:00:00.0000000Z"), now).expect("read");
        assert_eq!(
            left.expect("money").left,
            Amount::Usd(Usd::from_micros(90_500_000))
        );
        assert_eq!(
            balance(&lot("2026-05-31T00:00:00Z"), now).expect("read"),
            None
        );
        // A credit in the list is what was left at the last bill, and its use since then stands beside it.
        let credit = |ends: &str| balance(&lot(ends), now).expect("read").expect("money");
        let mut all = [
            credit("2026-07-31T00:00:00Z"),
            credit("2026-12-31T00:00:00Z"),
        ];
        let summary = |value: f64| {
            let left = json!({ "currency": "USD", "value": value });
            json!({ "properties": { "balanceSummary": { "estimatedBalance": left } } })
        };
        use_up(&mut all, &summary(100.0)).expect("read");
        let left = all.map(|credit| credit.left.in_dollars().expect("dollars").micros());
        assert_eq!(left, [90_500_000, 9_500_000], "the later one comes first");
        assert!(
            use_up(&mut [], &json!({})).is_err(),
            "never taken for unused"
        );
        let broken = json!({ "id": "/a", "properties": {} });
        assert!(
            balance(&broken, now).is_err(),
            "what is left is not known, and never zero"
        );
    }
}
