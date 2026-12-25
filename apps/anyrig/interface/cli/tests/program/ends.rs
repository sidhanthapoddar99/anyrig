//! Clouds that hold only some ends, for the program as a person or an agent runs it: `up`, `up --count` and `run`.

use anyrig_fake::HeldEnds;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::Value;

use crate::computer::{Computer, text, wait, watched};

const UP: [&str; 6] = ["up", "--type", "t3.small", "--name", "demo", "--yes"];
const THREE: [&str; 8] = [
    "up", "--type", "t3.small", "--name", "demo", "--count", "3", "--yes",
];
const RUN: [&str; 6] = ["run", "--type", "t3.small", "--name", "demo", "--yes"];

/// With the command last, because everything behind it belongs to the command.
fn for_hours(words: &[&'static str], hours: &'static str) -> Vec<&'static str> {
    let mut all = [words, &["--for", hours]].concat();
    if words[0] == "run" {
        all.extend(["--", "true"]);
    }
    all
}

#[test]
fn an_end_that_is_too_far_starts_nothing_and_sets_no_money_aside() {
    let computer = Computer::ready();
    computer.cloud().hold_only(HeldEnds::DAILY);
    for words in [&UP[..], &THREE, &RUN] {
        let output = computer.run(&for_hours(words, "24h"));
        let said = text(&output.stderr);
        // The other numbers of `run` belong to the command.
        let code = if words == RUN {
            125
        } else {
            i32::from(Cause::Usage.exit_code())
        };
        assert_eq!(output.status.code(), Some(code), "{said}");
        assert!(said.contains("more than 23h"), "{said}");
    }
    assert_eq!(computer.cloud().starts(), 0);
    let plan = computer.result(&[&UP[..5], &["--for", "1h", "--dry-run"]].concat());
    assert_eq!(plan["caps"][0]["left"], 10_000_000 - 360_000, "{plan}");
}

/// The hours of such a cloud count from the begin of the server, wherever the clock stands.
#[test]
fn whole_hours_from_the_start_hold_for_all_three() {
    for words in [&UP[..], &THREE, &RUN] {
        let computer = Computer::ready();
        let cloud = computer.cloud();
        cloud.hold_only(HeldEnds::HOURLY);
        cloud.pass_time(SignedDuration::from_mins(12 * 60 + 34));
        let output = computer.run(&for_hours(words, "70m"));
        assert!(output.status.success(), "{}", text(&output.stderr));
        let ends = cloud.held().into_iter().map(|one| one.planned_end);
        let asked = "2026-01-01T13:44:00Z".parse().ok();
        assert!(ends.into_iter().all(|end| end == asked), "{words:?}");
        let left = cloud.left();
        assert_eq!(left.len(), if words == RUN { 0 } else { cloud.starts() });
        let end = "2026-01-01T13:39:00Z".parse().ok();
        assert!(left.iter().all(|one| one.end == end), "{left:?}");
    }
}

/// The cloud ends each server by its own schedule, and leaves the disk. Nobody has to ask for the rest.
#[test]
fn the_service_deletes_what_stays_of_a_whole_group() {
    let computer = watched(Computer::ready);
    let cloud = computer.cloud();
    cloud.hold_only(HeldEnds::DAILY);
    cloud.let_disks_stay();
    cloud.tell_what_stays();
    computer.result(&for_hours(&THREE, "1h"));
    wait("a first look", || {
        let last = computer.result(&["service"])["work"][0]["last"].take();
        (last != Value::Null).then_some(())
    });
    assert_eq!(cloud.disks().len(), 3);
    cloud.pass_time(SignedDuration::from_mins(65));
    wait("their disks", || cloud.disks().is_empty().then_some(()));
    wait("their records", || {
        (computer.result(&["ps"])["open_servers"] == 0).then_some(())
    });
}

/// A look asks the provider, and the ends come before the service has heard the answer. That answer says that all still
/// run, and what stays costs money until the next look.
#[test]
fn ends_in_the_middle_of_a_look_are_seen_right_after_it() {
    let computer = watched(Computer::ready);
    let cloud = computer.cloud();
    cloud.hold_only(HeldEnds::DAILY);
    cloud.let_disks_stay();
    cloud.tell_what_stays();
    computer.result(&for_hours(&THREE, "1h"));
    computer.result(&["service", "stop"]);
    let words = ["service", "run"];
    let service = computer.until_told("--default-signal=INT,HUP", "service.looked", &words);
    assert_eq!(cloud.disks().len(), 3);
    cloud.pass_time(SignedDuration::from_mins(65));
    service.go();
    wait("their disks", || cloud.disks().is_empty().then_some(()));
    wait("their records", || {
        (computer.result(&["ps"])["open_servers"] == 0).then_some(())
    });
}
