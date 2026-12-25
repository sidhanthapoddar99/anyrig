//! `anyrig cost`, `credits` and `report`: what was spent, what the providers say about it, and what nobody knows.

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, text, write_config},
    pty::Pty,
};

/// A program that asks every minute would pay every minute.
#[test]
fn only_a_yes_to_the_price_pays_for_a_bill() {
    let computer = Computer::ready();
    computer.up("demo", &["--for", "2h"]);
    let why = computer.refused(&["cost", "--billed"], Cause::Usage);
    assert!(
        why["message"]
            .as_str()
            .is_some_and(|its| its.contains("$0.02")),
        "{why}"
    );
    let mut pty = Pty::start(&computer.command(&["cost", "--billed"]), (160, 50), true);
    pty.wait_for("Type y for yes: ", 0);
    assert!(pty.text().contains("charge up to $0.02"), "{}", pty.text());
    pty.write("n\r");
    assert_eq!(
        pty.ended().code(),
        Some(i32::from(Cause::Stopped.exit_code()))
    );
    assert_eq!(computer.cloud().bill_questions(), 0);

    let bill = computer.result(&["cost", "--billed", "--yes"]);
    assert_eq!(computer.cloud().bill_questions(), 1);
    assert_eq!(bill["asked_for"], 20_000);
    // It is new enough now, and nobody is asked.
    computer.result(&["cost", "--billed"]);
    assert_eq!(computer.cloud().bill_questions(), 1);
    computer.refused(&["cost", "--billed", "--refresh"], Cause::Usage);
    assert_eq!(computer.cloud().bill_questions(), 1);
}

/// The service looks at the servers for as long as they run, and never at what a provider charges for.
#[test]
fn the_service_never_asks_for_a_bill() {
    let computer = Computer::watched();
    computer.cloud().count();
    computer.up("demo", &["--for", "2h"]);
    computer
        .cloud()
        .pass_time(jiff::SignedDuration::from_hours(3));
    let began = std::time::Instant::now();
    while computer.result(&["ps"])["servers"] != json!([]) {
        assert!(began.elapsed().as_secs() < 20, "it never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for words in [&["cost"][..], &["report"], &["status"], &["history"]] {
        computer.result(words);
    }
    assert_eq!(computer.cloud().bill_questions(), 0);
    assert_eq!(computer.cloud().calls(anyrig_fake::Operation::Balances), 0);
}

fn total(report: &Value) -> (Value, Value) {
    (report["total"]["cost"].clone(), report["at_least"].clone())
}

/// What a person said about a damaged record counts in the caps, so the report has it too.
#[test]
fn a_damaged_record_makes_a_report_the_least_until_somebody_says_its_cost() {
    let computer = Computer::ready();
    // Not in the first moment of a month, which belongs to the one before where the time is UTC.
    computer
        .cloud()
        .pass_time(jiff::SignedDuration::from_hours(1));
    let id = computer.up("demo", &["--for", "2h"]);
    computer.up("other", &["--for", "2h"]);
    computer.damage(&id);
    computer.result(&["down", &id]);
    let report = computer.result(&["cost"]);
    // The other one has only begun, and a begun hour counts whole.
    assert_eq!(total(&report), (json!(360_000), json!(true)));
    let said = computer.run(&["cost"]);
    let said = text(&said.stdout);
    for words in [
        "at least $0.36",
        "anyrig cost --not-known",
        "stood idle is not known",
    ] {
        assert!(said.contains(words), "{said}");
    }

    let mut pty = Pty::start(&computer.command(&["cost", &id, "1.5"]), (160, 50), true);
    pty.wait_for("Type y for yes: ", 0);
    pty.write("y\r");
    assert!(pty.ended().success(), "{}", pty.text());
    for by in ["project", "server", "account", "day"] {
        let report = computer.result(&["cost", "--by", by]);
        assert_eq!(total(&report), (json!(1_860_000), json!(false)), "{by}");
        let rows = report["rows"].as_array().expect("rows").iter();
        let sum: u64 = rows.filter_map(|row| row["cost"].as_u64()).sum();
        assert_eq!(sum, 1_860_000, "{by}");
    }
    // Nobody knows whether it belonged to this project.
    let report = computer.result(&["report", "--project", "weave"]);
    assert_eq!(total(&report), (json!(360_000), json!(true)));
}

/// A credit is kept beside the caps, and one that a person typed in is only the most there can be.
#[test]
fn a_credit_that_somebody_typed_in_opens_no_room() {
    let computer = Computer::ready();
    write_config(
        &computer,
        &crate::computer::CONFIG.replace("day = 10", "day = 0.5"),
    );
    computer.result(&[
        "credits",
        "add",
        "--account",
        "work",
        "--name",
        "Startup",
        "--amount",
        "5000",
    ]);
    let credits = computer.result(&["credits"]);
    let mine = credits["accounts"][0]["credits"]
        .as_array()
        .expect("credits")
        .iter();
    let mut mine = mine.filter(|one| one["name"] == "Startup");
    let mine = mine.next().expect("the one that was typed in");
    assert_eq!(
        (&mine["left"]["dollars"], &mine["at_most"]),
        (&json!(5_000_000_000_u64), &json!(true))
    );
    let up = ["up", "--type", "t3.small", "--for", "2h", "--yes"];
    computer.refused(&up, Cause::CapReached);
}
