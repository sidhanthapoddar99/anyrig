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
    cloud.count();
    computer.a_while_later();
    let quotas = computer.result(&["quotas"]);
    let one = &quotas["quotas"][0];
    assert_eq!((&one["used"], &one["most"]), (&json!(0), &json!(1)));
    cloud.pass_time(SignedDuration::from_secs(1));
    computer.up("first", &["--key", "k"]);
    cloud.pass_time(SignedDuration::from_secs(1));

    let asked = cloud.calls(Operation::Start);
    let words = ["up", "--type", TYPE, "--name", "second", "--yes"];
    let refused = computer.refused(&words, Cause::QuotaFull);
    let fix = refused["fix"].as_str().unwrap_or_default();
    assert!(fix.contains("https://"), "{refused}");
    assert_eq!(
        cloud.calls(Operation::Start),
        asked,
        "nobody was asked for it"
    );
    let plan = [&words[..5], &["--dry-run"]].concat();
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
    computer.a_while_later();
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
    cloud.count();
    computer.result(&["ps", "--all"]);
    let asked = cloud.calls(Operation::Account);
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
    assert_eq!(cloud.calls(Operation::Account), asked);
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
    // A refusal for too many calls would hold the prices back too.
    for _ in 0..20 {
        cloud.make_trouble(Operation::Reservations, Trouble::Offline);
    }
    assert_eq!(computer.result(&plan)["server_type"], "c7g.8xlarge");
}

/// A person hears it before they agree to anything, and a group that may be smaller goes on with what there is.
#[test]
fn a_group_of_five_with_room_for_two_says_so_before_anybody_agrees() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.set_quota(TYPE, 2);
    computer.a_while_later();
    let five = ["up", "--type", TYPE, "--name", "demo", "--count", "5"];
    for more in ["--dry-run", "--yes"] {
        let refused = computer.refused(&[&five[..], &[more]].concat(), Cause::QuotaFull);
        let says = refused["message"].as_str().unwrap_or_default();
        assert!(says.contains("Only 2 of 5 servers have room"), "{refused}");
    }
    assert_eq!(cloud.starts(), 0);

    let two = [&five[..], &["--at-least", "2"]].concat();
    let plan = said(&computer, &[&two[..], &["--dry-run"]].concat());
    assert!(plan.contains("There is room for 2 of 5"), "{plan}");
    let started = computer.result(&two);
    assert_eq!(started["servers"].as_array().map(Vec::len), Some(2));
    assert_eq!(started["why_not_all"]["cause"], "quota-full");
    assert_eq!(cloud.starts(), 2, "nobody was asked for a third one");
}

/// The provider counts a machine that the account holds as used, before a server is in it.
#[test]
fn a_machine_that_the_account_holds_needs_no_room_in_a_quota() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.set_quota(TYPE, 2);
    let words = [
        "up",
        "--type",
        TYPE,
        "--name",
        "demo",
        "--dry-run",
        "--count",
    ];
    cloud.reserve("capacity reservation", Some(TYPE), (Some(3), Some(0)), None);
    computer.a_while_later();
    let plan = said(&computer, &[&words[..], &["5"]].concat());
    assert!(plan.contains("so the provider decides"), "{plan}");
    let refused = computer.refused(&[&words[..], &["6"]].concat(), Cause::QuotaFull);
    let says = refused["message"].as_str().unwrap_or_default();
    assert!(says.contains("Only 5 of 6 servers have room"), "{refused}");
}

#[test]
fn a_command_on_a_new_server_needs_room_for_it_too() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.set_quota(TYPE, 0);
    computer.a_while_later();
    let run = ["run", "--type", TYPE, "--yes", "--", "true"];
    let output = computer.run(&run);
    let full = i32::from(Cause::QuotaFull.exit_code());
    assert_eq!(output.status.code(), Some(full), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("is too small"));
    assert_eq!(cloud.starts(), 0);
}

/// What the provider lets one account have and what its quotas hold are asked in one place. Both refuse before a
/// question and before money is set aside, and where one server at a time is allowed no group gets smaller to fit.
#[test]
fn a_limit_of_the_account_and_a_quota_refuse_every_kind_of_start() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.limit(1, 4, 10, 12);
    cloud.set_quota(TYPE, 5);
    computer.a_while_later();
    let up = ["up", "--type", TYPE, "--name", "demo", "--yes"];
    let two = [&up[..], &["--count", "2"]].concat();
    let one_will_do = [&two[..], &["--at-least", "1"]].concat();
    let too_long = [&up[..], &["--for", "13h"]].concat();
    cloud.count();
    computer.refused(&two, Cause::QuotaFull);
    computer.refused(&one_will_do, Cause::QuotaFull);
    computer.refused(&too_long, Cause::Unsupported);
    assert_eq!(cloud.calls(Operation::Quotas), 0, "nobody was asked");

    computer.up("first", &[]);
    let run = ["run", "--type", TYPE, "--yes", "--", "true"];
    for words in [&up[..], &one_will_do, &run] {
        let output = computer.run(words);
        let full = i32::from(Cause::QuotaFull.exit_code());
        assert_eq!(output.status.code(), Some(full), "{}", text(&output.stderr));
    }
    assert_eq!(cloud.starts(), 1);
    let servers = computer.result(&["ps"]);
    assert_eq!(servers["servers"].as_array().map(Vec::len), Some(1));

    // And the other way round: the account may have more, and the quota is full.
    cloud.limit(3, 9, 9, 12);
    cloud.set_quota(TYPE, 1);
    computer.a_while_later();
    computer.refused(&up, Cause::QuotaFull);
    assert_eq!(cloud.starts(), 1);
}
