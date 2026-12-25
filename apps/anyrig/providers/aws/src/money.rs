//! What the account has left and what AWS billed. Neither ever opens room in a cap: a cap counts what a server costs,
//! whoever pays for it.

mod bill;
mod credits;
mod lines;

use anyrig_provider_contract::{Balance, Bill, Billing, Failure};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::civil::Date;

use crate::Aws;

#[async_trait]
impl Billing for Aws {
    async fn balances(&self) -> Result<Vec<Balance>, Failure> {
        Ok(self.caller.credits().await?)
    }

    async fn bill(&self, from: Date, until: Date) -> Result<Bill, Failure> {
        self.caller.bill(from, until).await
    }

    /// The most that it can be. A short bill costs three or four cents, and nobody knows before how long it is.
    fn price_of_asking(&self) -> Usd {
        bill::MOST
    }
}

/// An amount as AWS writes one, such as `-0.0000001234` or `1.2E-7`, in a trillionth: whether it is below nothing, and
/// how much. Anything else is no amount.
fn decimal(text: &str) -> Option<(bool, u128)> {
    let (is_below, text) = match text.strip_prefix('-') {
        Some(text) => (true, text),
        None => (false, text),
    };
    let (number, power) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let power: i32 = power.parse().ok()?;
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let digits = format!("{whole}{part}");
    let is_number = !whole.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number || digits.len() > 30 || power.abs() > 30 {
        return None;
    }
    let shift = 12 + power - i32::try_from(part.len()).ok()?;
    let digits: u128 = digits.parse().ok()?;
    let factor = 10_u128.checked_pow(shift.unsigned_abs())?;
    let amount = if shift < 0 {
        digits / factor
    } else {
        digits.checked_mul(factor)?
    };
    Some((is_below, amount))
}

const MICRO: u128 = 1_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_read_as_aws_writes_it_or_not_at_all() {
        for (text, amount) in [
            ("12.5", (false, 12_500_000_000_000)),
            ("-0.0000001234", (true, 123_400)),
            ("1.2E-7", (false, 120_000)),
            ("-3e2", (true, 300_000_000_000_000)),
            ("0", (false, 0)),
            ("0.00000000000049", (false, 0)),
        ] {
            assert_eq!(decimal(text), Some(amount), "{text}");
        }
        for broken in ["", "-", ".5", "1,5", "1.2.3", "NaN", "1e", "1e99", "+1"] {
            assert_eq!(decimal(broken), None, "{broken}");
        }
    }
}
