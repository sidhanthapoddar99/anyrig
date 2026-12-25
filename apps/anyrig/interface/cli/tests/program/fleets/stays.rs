//! What goes on longer than the work: a member that somebody extended, and one that has the only copy of a result.

use super::*;

/// A fleet of two servers without work for four hours. They cost $2.88 until then.
fn two(limit: &str) -> Many {
    let many = Many::new();
    many.computer.result(&[
        "fleets",
        "start",
        "bench",
        "--type",
        "t3.small",
        "--count",
        "2",
        "--max-usd",
        limit,
        "--yes",
    ]);
    many
}

fn state(fleet: &Value, number: usize) -> &str {
    let its = &fleet["members"][number - 1]["state"];
    its.as_str().expect("a state")
}

const LONGER: [&str; 5] = ["extend", "bench-1", "--for", "1h", "--yes"];

#[test]
fn only_the_member_that_a_person_extended_outlives_its_fleet() {
    let many = two("3.30");
    many.computer.result(&LONGER);
    let cloud = many.computer.cloud();
    cloud.pass_time(SignedDuration::from_mins(4 * 60 + 5));
    many.looks();
    assert_eq!(many.servers().len(), 1);
    let fleet = many.show();
    assert_ne!(fleet["state"], "gone", "{fleet}");
    assert_eq!(state(&fleet, 2), "ended", "{fleet}");
    cloud.pass_time(SignedDuration::from_hours(1));
    many.looks();
    assert_eq!(many.show()["state"], "gone");
    many.is_over("the later end");
}

#[test]
fn a_longer_life_stays_below_the_limit_of_the_fleet() {
    let many = two("3.20");
    let why = many.refused(&LONGER, Cause::CapReached);
    assert!(why.to_string().contains("bench"), "{why}");
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
    many.is_over("the end");
}

#[test]
fn a_server_whose_results_cannot_come_stays_until_the_end_of_the_fleet() {
    let many = Many::new();
    // The first server leaves nothing under the name that has to come here.
    let leaves = "[ \"$ANYRIG_FLEET_NUMBER\" = 1 ] || echo done >result";
    let into = many.file("results").display().to_string();
    let words = [
        "fleets",
        "start",
        "bench",
        "--type",
        "t3.small",
        "--count",
        "2",
        "--for",
        "2h",
        "--max-usd",
        "3",
        "--each",
        "--pull",
        "result",
        "--into",
        &into,
        "--yes",
        "--json",
        "--",
        "sh",
        "-c",
        leaves,
    ];
    many.computer.result_of(&words);
    let (_, fleet) = many.waits();
    assert_eq!(fleet["members"][0]["holds_results"], true, "{fleet}");
    assert_eq!(fleet["members"][1]["holds_results"], false, "{fleet}");
    assert_eq!(many.servers().len(), 1);
    let said = many.computer.run(&["fleets", "show", "bench"]);
    let said = text(&said.stdout);
    assert!(
        said.contains("Results only there") && said.contains("bench-1"),
        "{said}"
    );
    many.computer
        .cloud()
        .pass_time(SignedDuration::from_hours(3));
    many.looks();
    many.is_over("the end of the fleet");
}

/// A need takes the best machine that has it, and every member is of that kind.
#[test]
fn a_fleet_may_ask_for_what_it_needs_and_for_spot() {
    let many = Many::new();
    many.computer.cloud().rent_spot();
    many.computer.result(&[
        "fleets",
        "start",
        "bench",
        "--need",
        "cpus=2,mem=2G",
        "--capacity",
        "spot",
        "--count",
        "3",
        "--max-usd",
        "5",
        "--yes",
    ]);
    let open = many.computer.result(&["ps"]);
    let open = open["servers"].as_array().expect("a list");
    assert_eq!(open.len(), 3);
    for one in open {
        assert_eq!(one["server_type"], open[0]["server_type"]);
    }
    let fleet = many.show();
    assert_eq!(fleet["paid"], "spot", "{fleet}");
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
    many.is_over("the end");
}
