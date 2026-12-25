//! The comparison with a price site, on two small lists that are made up for it.

use serde_json::{Value, json};

#[path = "../examples/check_prices.rs"]
#[allow(dead_code, reason = "its command line is not needed here")]
mod check;

/// A type as anyrig lists it. The disk and the address make it 8,000 millionths dearer.
fn our(name: &str, price: u64, cpus: u64) -> Value {
    json!({
        "provider": "aws", "account": "a", "region": "r", "server_type": name, "capacity": "on-demand",
        "price_per_hour": price + 8_000,
        "specs": {"cpus": cpus, "memory_mib": 1536, "gpus": {"count": 0}, "arch": "x86_64"},
    })
}

fn their(name: &str, price: &str, cpus: u64) -> Value {
    json!({
        "instance_type": name, "vCPU": cpus, "memory": 1.5, "GPU": 0, "arch": ["x86_64"],
        "pricing": {"r": {"linux": {"ondemand": price}}},
    })
}

#[test]
fn one_wrong_price_and_one_wrong_amount_are_found_and_nothing_else() {
    let ours = json!({"result": {"types": [
        our("a", 100_000, 2), our("b", 200_000, 4), our("c", 300_000, 8), our("d", 400_000, 16),
        // Three percent more than it should be, and one with half its CPUs.
        our("e", 515_000, 32), our("f", 600_000, 24), our("only-here", 1, 1),
    ]}});
    let theirs = json!([
        their("a", "0.1", 2),
        their("b", "0.2", 4),
        their("c", "0.300000", 8),
        their("d", "0.4", 16),
        their("e", "0.5", 32),
        their("f", "0.6", 48),
        their("only-there", "9", 1),
    ]);
    let (added, off) = check::compare(&check::ours(&ours), &check::theirs(&theirs));
    assert_eq!(
        added,
        ["r: anyrig adds $0.008000 for the disk and the address"]
    );
    assert_eq!(
        off,
        [
            "e, r: the price is $0.515000 here and $0.500000 there",
            "f, r: 24 CPUs here and 48 there",
        ]
    );
}
