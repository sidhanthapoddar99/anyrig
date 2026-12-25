//! When an answer is so old that asking again tells something new.

use jiff::{SignedDuration, Timestamp};

/// A provider counts a bill about once a day, and some charge for each question.
const BILL: SignedDuration = SignedDuration::from_hours(24);
/// Asking for a balance is free, and it changes while a server runs.
const BALANCE: SignedDuration = SignedDuration::from_hours(1);

/// Whether a bill that was read then still stands. One that the provider will not change any more always does.
pub(crate) fn bill(read_at: Timestamp, is_final: bool, now: Timestamp) -> bool {
    is_final || is_younger(read_at, BILL, now)
}

pub(crate) fn balance(read_at: Timestamp, now: Timestamp) -> bool {
    is_younger(read_at, BALANCE, now)
}

/// An answer from the future comes from a clock that was set back, and nobody knows how old it is.
fn is_younger(read_at: Timestamp, most: SignedDuration, now: Timestamp) -> bool {
    let age = now.duration_since(read_at);
    !age.is_negative() && age < most
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_that_costs_money_is_not_asked_twice_a_day() {
        let at = |text: &str| -> Timestamp { text.parse().expect("a time") };
        let read = at("2026-12-25T10:00:00Z");
        assert!(bill(read, false, at("2026-12-26T09:59:59Z")));
        assert!(!bill(read, false, at("2026-12-26T10:00:00Z")));
        assert!(bill(read, true, at("2036-12-26T10:00:00Z")));
        assert!(!bill(read, false, at("2026-12-25T09:59:59Z")));
        assert!(!balance(read, at("2026-12-25T11:00:00Z")));
    }
}
