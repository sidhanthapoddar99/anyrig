//! What is kept costs money every day, so it counts in every cap and in every sum, and an unknown price is no price of
//! nothing.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::json;

use super::{DAY, Keeps};
use crate::computer::{CONFIG, text, write_config};

#[test]
fn a_price_that_nobody_knows_and_a_price_of_nothing_make_nothing() {
    for trouble in [Trouble::NoPrice, Trouble::FreeOfCharge] {
        let keeps = Keeps::new();
        let cloud = keeps.computer.cloud();
        cloud.make_trouble(Operation::KeptPrice, trouble);
        let (code, answer) = keeps.computer.json(&["bucket", "make", "one"]);
        assert_ne!(code, 0, "{answer}");
        assert_ne!(answer["error"]["cause"], "internal", "{answer}");
        assert_eq!(cloud.kept_left(), [] as [String; 0]);
        assert_eq!(keeps.open("bucket").len(), 0);
    }
}

/// The caps are asked where a server is started too, and what is kept has taken its part of them.
#[test]
fn what_is_kept_takes_room_from_a_server() {
    let keeps = Keeps::new();
    write_config(&keeps.computer, &CONFIG.replace("day = 10", "month = 1.2"));
    keeps.computer.up("demo", &["--for", "1h"]);
    // The disk has 8 GiB, and they cost $0.40 in a month.
    let make = ["snapshot", "make", "demo", "--name", "disk"];
    let plan = keeps.computer.result(&[&make[..], &["--dry-run"]].concat());
    assert_eq!(
        (&plan["planned"], &plan["per_month"]),
        (&json!(true), &json!(400_000))
    );
    assert_eq!(keeps.computer.cloud().kept_left(), [] as [String; 0]);
    keeps
        .computer
        .result(&[&make[..], &["--keep-for", "60d"]].concat());
    keeps.computer.result(&["down", "demo"]);
    // $0.36 are spent, so $0.72 for two hours would have fitted without it.
    let up = ["up", "--type", "t3.small", "--for", "2h", "--yes"];
    let why = keeps.computer.refused(&up, Cause::CapReached);
    assert!(why["message"].to_string().contains("month"), "{why}");
    keeps.computer.result(&["snapshot", "rm", "disk"]);
    keeps.computer.result(&up);
}

/// The fake cloud bills by the hour. anyrig's own count is never below that, also after the size has changed.
#[test]
fn anyrig_never_counts_less_than_the_bill() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write_large("data/model");
    let cloud = keeps.computer.cloud();
    cloud.pass_time(DAY * 2);
    keeps
        .computer
        .result(&["bucket", "copy", &from, "bucket:one/model"]);
    cloud.pass_time(DAY * 5);
    keeps.computer.result(&["bucket", "ls", "--now"]);
    cloud.pass_time(DAY * 5);
    let one = &keeps.open("bucket")[0];
    let counted = one["cost_so_far"].as_u64().expect("an amount");
    assert!(counted >= cloud.bill().micros(), "{one}");
    assert!(counted > 0);
    keeps
        .computer
        .result(&["bucket", "rm", "one", "--files", "1"]);
    let past = keeps.computer.result(&["bucket", "ls", "--all"]);
    let gone = &past["kept"][0];
    assert_eq!(
        (&gone["open"], &gone["per_month"]),
        (&json!(false), &json!(0))
    );
    assert!(gone["cost_so_far"].as_u64() >= Some(counted), "{gone}");
}

/// A record that nobody can read may cost anything, so nobody says that nothing is kept.
#[test]
fn a_damaged_record_closes_the_caps_and_stays_in_sight() {
    let keeps = Keeps::new();
    let id = keeps.make("one", &[]);
    keeps.computer.damage(&id);
    let up = ["up", "--type", "t3.small", "--yes"];
    keeps.computer.refused(&up, Cause::RecordDamaged);
    for list in ["ps", "status"] {
        let said = keeps.computer.run(&[list]);
        let said = text(&said.stdout);
        assert!(
            said.contains("not known") && said.contains(&id),
            "{list}: {said}"
        );
    }
    keeps.computer.result(&["bucket", "rm", &id]);
    assert_eq!(keeps.computer.cloud().kept_left(), [] as [String; 0]);
}
