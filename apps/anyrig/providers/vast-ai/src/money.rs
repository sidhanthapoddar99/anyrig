//! Amounts out of JSON, where they stand as numbers with many decimals.

use anyrig_types::money::Usd;
use serde_json::Value;

/// A price in dollars, rounded up to the next millionth, so that no sum is ever too low. Nothing when it is
/// missing or is no number above zero, because such a price would be a guess.
pub(crate) fn price(value: &Value) -> Option<Usd> {
    read(value, true).filter(|price| *price > Usd::ZERO)
}

/// What a charge took, rounded up. Zero is an amount here.
pub(crate) fn charge(value: &Value) -> Option<Usd> {
    read(value, true)
}

/// What is left on an account, rounded down. An account can stand below zero, and then nothing is left.
pub(crate) fn left(value: &Value) -> Option<Usd> {
    if value.as_f64()? < 0.0 {
        return Some(Usd::ZERO);
    }
    read(value, false)
}

/// By the digits of the number, because a product with a million can come out a little above or below. What
/// stands behind the ninth one is no price but the noise of a sum, and it would make two equal prices differ.
fn read(value: &Value, up: bool) -> Option<Usd> {
    let number = value.as_f64().filter(|number| *number >= 0.0)?;
    let text = format!("{number:.9}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, "0"));
    let (kept, rest) = part.split_at(part.len().min(6));
    let amount = Usd::parse(&format!("{whole}.{kept}"))?;
    if up && rest.bytes().any(|digit| digit != b'0') {
        return amount.checked_add(Usd::from_micros(1));
    }
    Some(amount)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_price_goes_up_and_what_is_left_goes_down() {
        let micros = |usd: Option<Usd>| usd.map(Usd::micros);
        assert_eq!(micros(price(&json!(0.35))), Some(350_000));
        assert_eq!(micros(price(&json!(0.3500001))), Some(350_001));
        assert_eq!(micros(left(&json!(0.3500009))), Some(350_000));
        assert_eq!(micros(price(&json!(1e-9))), Some(1));
        assert_eq!(micros(price(&json!(2))), Some(2_000_000));
        assert_eq!(micros(price(&json!(0.1 + 0.2))), Some(300_000));
        assert_eq!(micros(left(&json!(-0.5))), Some(0));
        assert_eq!(micros(charge(&json!(0))), Some(0));
        for wrong in [json!(0), json!(-1), json!("0.5"), json!(null), json!([1])] {
            assert_eq!(price(&wrong), None, "{wrong}");
        }
        for unknown in [json!(null), json!("5"), json!({})] {
            assert_eq!(left(&unknown), None, "{unknown}");
        }
    }
}
