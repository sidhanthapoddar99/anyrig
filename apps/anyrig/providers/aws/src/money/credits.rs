//! The credits of the account: how much is left of each and when it ends. AWS uses the one that ends first by itself.

use anyrig_provider_contract::{Amount, Balance};
use anyrig_types::money::Usd;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::{MICRO, decimal};
use crate::{
    call::Caller,
    refused::{Refused, unreadable},
    registry::time,
};

const RIGHT: &str = "billing:GetCredits";
/// AWS refuses to look back for more than a year. A leap year is longer, so this is never too much.
const BACK: SignedDuration = SignedDuration::from_hours(364 * 24);
/// AWS says for each credit what it pays for. When it says nothing, that is not known, and it is never taken for
/// everything.
const NOT_SAID: &str = "AWS does not say what it pays for";

impl Caller {
    pub(super) async fn credits(&self) -> Result<Vec<Balance>, Refused> {
        let account = self.account().await?;
        let now = self.clock.now();
        let asked = json!({
            "accountId": account,
            "startDate": now.checked_sub(BACK).unwrap_or(Timestamp::UNIX_EPOCH).as_second(),
        });
        let place = ("us-east-1", "billing");
        let answer = self.json(place, "AWSBilling.GetCredits", &asked).await?;
        let credits = answer.get("credits").and_then(Value::as_array);
        // Only an empty list means that there are none.
        let credits = credits.ok_or_else(|| unreadable(RIGHT, "it has no credits"))?;
        if answer.get("nextToken").is_some_and(|next| !next.is_null()) {
            return Err(unreadable(RIGHT, "it has more pages than AWS documents"));
        }
        let read = |credit| balance(credit, now).map_err(|why| unreadable(RIGHT, why));
        let all: Result<Vec<_>, _> = credits.iter().map(read).collect();
        Ok(all?.into_iter().flatten().collect())
    }
}

/// `None` for one that is used up or has ended. The message names no description, because that can name a person.
fn balance(credit: &Value, now: Timestamp) -> Result<Option<Balance>, &'static str> {
    let word = |name: &str| credit.get(name).and_then(Value::as_str);
    let day = |name: &str| match credit.get(name).filter(|time| !time.is_null()) {
        Some(value) => time(value).map(Some).ok_or("a date in it is broken"),
        None => Ok(None),
    };
    let (used_up, expires) = (day("exhaustDate")?, day("endDate")?);
    if used_up.is_some() || expires.is_some_and(|end| end <= now) {
        return Ok(None);
    }
    // The first one counts bills that are still open, and so it is the smaller one.
    let left = amount(credit, "estimatedAmount")?.or(amount(credit, "remainingAmount")?);
    let left = left.ok_or("a credit in it does not say what is left")?;
    if matches!(
        left,
        Amount::Usd(Usd::ZERO) | Amount::Units { thousandths: 0, .. }
    ) {
        return Ok(None);
    }
    let products = credit.get("applicableProductNames");
    let products = products.and_then(Value::as_array).into_iter().flatten();
    let mut only_for: Vec<_> = products
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if only_for.is_empty() {
        only_for.push(NOT_SAID.to_owned());
    }
    // AWS's own model writes the ID as a number, and its page as a text.
    let id = match credit.get("creditId") {
        Some(Value::String(id)) => id.clone(),
        Some(Value::Number(id)) => id.to_string(),
        _ => return Err("a credit in it has no ID"),
    };
    let name = word("description").or(word("creditType"));
    Ok(Some(Balance {
        name: name.unwrap_or("credit").to_owned(),
        id,
        left,
        first: amount(credit, "initialAmount")?,
        only_for,
        per_hour: None,
        expires,
        as_of: now,
    }))
}

/// Rounded down, because nobody should count on money that is not there. Below nothing is nothing left. Another
/// currency stays what it is, because nobody here knows what it is worth.
fn amount(credit: &Value, name: &str) -> Result<Option<Amount>, &'static str> {
    let Some(value) = credit.get(name).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let word = |name: &str| value.get(name).and_then(Value::as_str);
    let (is_below, parts) = word("currencyAmount")
        .and_then(decimal)
        .ok_or("an amount in it is broken")?;
    let parts = if is_below { 0 } else { parts };
    let fits = |parts: u128| u64::try_from(parts).map_err(|_| "an amount in it is too large");
    Ok(Some(match word("currencyCode") {
        Some("USD") => Amount::Usd(Usd::from_micros(fits(parts / MICRO)?)),
        Some(other) => Amount::Units {
            name: other.to_owned(),
            thousandths: fits(parts / (MICRO * 1000))?,
            worth: None,
        },
        None => return Err("an amount in it has no currency"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credit_shows_only_while_something_of_it_is_left() {
        let now = Timestamp::from_second(1_800_000_000).expect("a time");
        let usd = |amount: &str| json!({ "currencyAmount": amount, "currencyCode": "USD" });
        let credit = |change: &[(&str, Value)]| {
            let mut credit = json!({
                "creditId": "1", "description": "Promo", "initialAmount": usd("100"),
                "remainingAmount": usd("50"), "estimatedAmount": usd("40.129999999"),
            });
            for (name, value) in change {
                credit[*name] = value.clone();
            }
            balance(&credit, now)
        };
        let left = credit(&[]).expect("read").expect("one");
        assert_eq!(left.left, Amount::Usd(Usd::from_micros(40_129_999)));
        assert_eq!(
            (left.expires, left.only_for),
            (None, vec![NOT_SAID.to_owned()])
        );
        for gone in [
            ("endDate", json!(1_799_999_999)),
            ("exhaustDate", json!(1_700_000_000)),
            ("estimatedAmount", usd("0")),
            ("estimatedAmount", usd("-3")),
        ] {
            assert_eq!(credit(std::slice::from_ref(&gone)), Ok(None), "{gone:?}");
        }
        assert!(credit(&[("estimatedAmount", usd("much"))]).is_err());
        assert!(credit(&[("endDate", json!("soon"))]).is_err());
        let euro = json!({ "currencyAmount": "3.5", "currencyCode": "EUR" });
        let other = credit(&[("estimatedAmount", euro)])
            .expect("read")
            .expect("one");
        assert_eq!(other.left.in_dollars(), None);
    }
}
