//! `--capacity any` through the whole program: a spot server while there is one, and never two servers for one wish.

use serde_json::Value;

use super::Alone;
use crate::computer::text;

const UP: [&str; 7] = [
    "up",
    "--type",
    "t3.small",
    "--yes",
    "--capacity",
    "any",
    "--json",
];

/// The caps count the dearer one, whichever starts.
#[test]
fn any_starts_a_spot_server_while_there_is_one() {
    let alone = Alone::new();
    let started = alone.computer.result_of(&UP);
    assert_eq!(started["capacity"], "spot", "{started}");
    assert_eq!(started["spot"]["why_not"], Value::Null, "{started}");
    assert_eq!(started["most_it_can_cost"], 4 * 360_000);
    assert_eq!(alone.computer.cloud().starts(), 1);
}

#[test]
fn without_a_spot_server_one_on_demand_starts_and_the_person_hears_why() {
    let alone = Alone::new();
    alone.computer.cloud().run_out_of_spot(false);
    let started = alone.computer.result_of(&UP);
    assert_eq!(started["capacity"], "on-demand", "{started}");
    assert_ne!(started["spot"]["why_not"], Value::Null, "{started}");
    let said = alone.computer.run(&UP[..6]);
    let words = [text(&said.stdout), text(&said.stderr)].concat();
    assert!(words.contains("on demand"), "{words}");
    assert_eq!(alone.computer.cloud().left().len(), 2);
}

/// The answer to a start can be lost. Asking again with its key gives the same server, also when the other kind would be
/// tried first now.
#[test]
fn the_same_key_gives_the_same_server_whichever_kind_it_became() {
    let alone = Alone::new();
    let cloud = alone.computer.cloud();
    cloud.run_out_of_spot(false);
    let words = [&UP[..], &["--key", "once"]].concat();
    let first = alone.computer.result_of(&words);
    cloud.run_out_of_spot(true);
    let second = alone.computer.result_of(&words);
    assert_eq!(first["id"], second["id"]);
    assert_eq!(second["capacity"], "on-demand");
    assert_eq!(cloud.left().len(), 1);
}

/// A choice compares Spot at its price now and sets money aside at the one on demand. The person reads both before they
/// agree, and hears of it when none is left at the start.
#[test]
fn a_choice_with_any_takes_spot_says_both_prices_and_falls_back_when_none_is_left() {
    let alone = Alone::new();
    let need = [
        "up",
        "--need",
        "cpus=2,mem=1G",
        "--account",
        "any",
        "--capacity",
        "any",
    ];
    let said = alone.computer.run(&[&need[..], &["--dry-run"]].concat());
    let said = text(&said.stdout).split_whitespace();
    let said = said.collect::<Vec<_>>().join(" ");
    for part in [
        "As Spot an hour costs $0.12/h now, and it can rise to $0.36/h, the price on demand. So $1.44 is set aside",
        "the same one on demand takes its place",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let start = [&need[..], &["--yes", "--json"]].concat();
    let started = alone.computer.result_of(&start);
    assert_eq!(started["capacity"], "spot", "{started}");
    assert_eq!(started["most_it_can_cost"], 4 * 360_000);
    alone.computer.cloud().run_out_of_spot(false);
    let started = alone.computer.result_of(&start);
    assert_eq!(started["capacity"], "on-demand", "{started}");
    assert_ne!(started["spot"]["why_not"], Value::Null, "{started}");
    assert_eq!(alone.computer.cloud().left().len(), 2);
}
