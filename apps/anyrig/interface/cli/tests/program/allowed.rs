//! What the accounts may have at once, what they have paid for already, and how many calls were made for it.

use anyrig_fake::{Operation, TYPE, Trouble};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::json;

use crate::computer::{Computer, text};

fn said(computer: &Computer, words: &[&str]) -> String {
    text(&computer.run(words).stdout).to_owned()
}

#[test]
fn a_full_quota_is_shown_and_refuses_a_start_with_a_way_out() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.set_quota(TYPE, 1);
    let quotas = computer.result(&["quotas"]);
    let one = &quotas["quotas"][0];
    assert_eq!((&one["used"], &one["most"]), (&json!(0), &json!(1)));
    cloud.pass_time(SignedDuration::from_secs(1));
    computer.up("first", &["--key", "k"]);
    cloud.pass_time(SignedDuration::from_secs(1));

    let asked = cloud.asked(Operation::Start);
    let words = ["up", "--type", TYPE, "--name", "second"];
    let refused = computer.refused(&words, Cause::QuotaFull);
    let fix = refused["fix"].as_str().unwrap_or_default();
    assert!(fix.contains("https://"), "{refused}");
    assert_eq!(
        cloud.asked(Operation::Start),
        asked,
        "nobody was asked for it"
    );
    let plan = [&words[..], &["--dry-run"]].concat();
    computer.refused(&plan, Cause::QuotaFull);
    // The request that comes again gets its own server and needs no more room.
    let again = ["up", "--type", TYPE, "--name", "first", "--key", "k"];
    assert_eq!(computer.result(&again)["outcome"], "reused");
}

/// What nobody can read is never shown as "nothing".
#[test]
fn what_the_login_may_not_read_is_not_known() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    let none = computer.result(&["reserved"]);
    assert_eq!(none["reserved"], json!([]));
    assert!(said(&computer, &["reserved"]).contains("has reserved nothing"));

    let computer = Computer::ready();
    let hidden = computer.cloud();
    hidden.hide_reservations();
    hidden.hide_quotas();
    computer.refused(&["reserved"], Cause::NotAllowed);
    computer.refused(&["quotas"], Cause::NotAllowed);
    let status = said(&computer, &["status"]);
    assert!(status.contains("its quotas are not known"), "{status}");
    computer.up("goes-on", &[]);
    assert_eq!(cloud.starts(), 0);
}

#[test]
fn the_calls_are_counted_and_the_status_reads_them_without_asking() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.allow(Operation::Everything, 4, 4);
    computer.result(&["ps", "--all"]);
    let asked = cloud.asked(Operation::Account);
    let calls = computer.result(&["status", "--calls"]);
    let mut all = calls["calls"].as_array().expect("a list").iter();
    let one = all
        .find(|one| one["name"] == "everything")
        .expect("counted");
    assert_eq!(
        (&one["last_minute"], &one["each_minute"]),
        (&json!(1), &json!(4))
    );
    assert!(
        one["holds_until"].is_string(),
        "looks leave the rest: {one}"
    );
    assert_eq!(cloud.asked(Operation::Account), asked);
    computer.refused(&["status", "--calls", "--offline"], Cause::Usage);
}

/// A place that is paid for already goes before a cheaper type, and only while the provider itself calls it free.
#[test]
fn a_need_takes_the_free_place_and_says_that_it_is_not_the_cheapest() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.rent_more_types();
    let place = (Some(1), Some(0));
    cloud.reserve("capacity reservation", Some("c7a.8xlarge"), place, None);
    let plan = ["up", "--need", "cpus=32,mem=64G", "--dry-run"];
    assert_eq!(computer.result(&plan)["server_type"], "c7a.8xlarge");
    let output = computer.run(&plan);
    let words = text(&output.stdout).to_owned() + text(&output.stderr);
    assert!(words.contains("goes before c7g.8xlarge"), "{words}");
    // The last answer is all there is now, and since then others may have taken the place.
    cloud.make_trouble(Operation::Reservations, Trouble::TooManyRequests);
    assert_eq!(computer.result(&plan)["server_type"], "c7g.8xlarge");
}
