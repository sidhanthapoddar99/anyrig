//! anyrig looks at what an account has reserved and how close it is to a quota. It never buys, changes or gives back
//! the first, and never asks for more of the second, so it asks for no right to do so either.

use anyrig_providers::{NAMES, policy};

/// Words in the names of such rights.
const NEVER: [&str; 9] = [
    "Purchase",
    "CapacityReservation\"",
    "ModifyReserved",
    "CreateReserved",
    "SavingsPlan\"",
    "Accept",
    "RequestServiceQuotaIncrease",
    "PutServiceQuota",
    "ReturnSavings",
];

#[test]
fn no_policy_asks_for_the_right_to_buy_or_to_raise_a_quota() {
    for policy in NAMES.iter().filter_map(|name| policy(name)) {
        for word in NEVER {
            assert!(!policy.contains(word), "{word} in {policy}");
        }
        // A star over a whole service would have them too.
        assert!(!policy.contains(":*\""), "{policy}");
    }
}
