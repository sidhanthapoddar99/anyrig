//! A program that is killed at any step. What the provider holds is found again, counted and deleted, and nothing is
//! made twice.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::json;

use super::{Keeps, LATE};
use crate::computer::text;

#[test]
fn a_bucket_whose_making_is_killed_at_any_step_is_found_or_was_never_there() {
    for step in [
        "keep.recorded",
        "keep.proof-written",
        "keep.asked",
        "keep.id-written",
        "keep.ready",
    ] {
        let keeps = Keeps::new();
        drop(
            keeps
                .computer
                .until(step, &["bucket", "make", "one", "--yes"]),
        );
        // It counts from before the provider was asked.
        let open = keeps.open("bucket");
        assert_eq!(open.len(), 1, "{step}");
        assert_eq!(open[0]["per_month"], 500_000, "{step}");
        keeps.computer.cloud().pass_time(LATE);
        keeps.settles();
        keeps.agrees();
        for one in keeps.open("bucket") {
            assert_eq!(one["state"], "ready", "{step}");
            keeps
                .computer
                .result(&["bucket", "rm", one["id"].as_str().expect("an ID")]);
        }
        keeps.agrees();
        assert_eq!(
            keeps.computer.cloud().kept_left(),
            [] as [String; 0],
            "{step}"
        );
    }
}

/// While nobody can say whether it came, it goes on counting, and nobody asks a second time.
#[test]
fn a_bucket_that_may_still_come_counts_until_that_is_known() {
    let keeps = Keeps::new();
    let late = Trouble::ShowsUpLate { minutes: 8 };
    drop(
        keeps
            .computer
            .until("keep.proof-written", &["bucket", "make", "one", "--yes"]),
    );
    let after = keeps.settles();
    let settled = &after["settled"][0];
    assert_eq!(
        (&settled["outcome"], &settled["kept"]),
        (&json!("unsettled"), &json!("bucket")),
        "{after}"
    );
    assert_eq!(keeps.open("bucket").len(), 1);

    // One that came, and whose answer was lost. No list shows it for a while.
    keeps.computer.cloud().make_trouble(Operation::Keep, late);
    let (code, answer) = keeps.computer.json(&["bucket", "make", "two"]);
    assert_eq!(code, i32::from(Cause::CannotTell.exit_code()), "{answer}");
    assert_eq!(keeps.open("bucket").len(), 2);
    keeps.computer.cloud().pass_time(LATE);
    keeps.settles();
    keeps.agrees();
    assert_eq!(keeps.open("bucket").len(), 1);
}

#[test]
fn a_deleting_that_is_killed_at_any_step_is_brought_to_its_end() {
    for step in [
        "keep.delete-recorded",
        "keep.delete-asked",
        "keep.gone",
        "keep.closed",
    ] {
        let keeps = Keeps::new();
        keeps.make("one", &[]);
        let place = keeps.place("bucket", "one");
        keeps.computer.cloud().put_by_hand(&place, "a", "one");
        let rm = ["bucket", "rm", "one", "--files", "1", "--yes"];
        drop(keeps.computer.until(step, &rm));
        keeps.settles();
        keeps.agrees();
        assert_eq!(keeps.open("bucket"), [] as [serde_json::Value; 0], "{step}");
        assert_eq!(keeps.computer.cloud().kept_left(), [] as [String; 0]);
    }
}

/// The person agreed to lose the files that they saw. One that came after that is not among them, also when the
/// deleting stops halfway and goes on later.
#[test]
fn a_file_that_comes_while_a_bucket_is_deleted_stays_with_it() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    cloud.put_by_hand(&place, "old", "one");
    let rm = ["bucket", "rm", "one", "--files", "1", "--yes"];
    drop(keeps.computer.until("keep.delete-recorded", &rm));
    cloud.pass_time(SignedDuration::from_mins(1));
    cloud.put_by_hand(&place, "new", "two");

    let after = keeps.settles();
    let why = &after["settled"][0]["problem"];
    assert_eq!(why["cause"], "in-the-way", "{after}");
    let message = why["message"].as_str().expect("text");
    assert!(
        message.contains("new") && message.contains("goes on costing money"),
        "{message}"
    );
    assert_eq!(keeps.files("one"), ["new"]);
    // Whoever sees that file can still say that it goes.
    keeps
        .computer
        .result(&["bucket", "rm", "one", "--files", "1"]);
    keeps.agrees();
    assert_eq!(cloud.kept_left(), [] as [String; 0]);
}

#[test]
fn a_date_that_was_moved_holds_also_when_the_program_dies_right_after() {
    let keeps = Keeps::new();
    let made = keeps.computer.result(&["bucket", "make", "one"]);
    let keep = ["bucket", "keep", "one", "--for", "60d", "--yes"];
    drop(keeps.computer.until("keep.date-moved", &keep));
    let open = keeps.open("bucket");
    assert!(
        open[0]["delete_on"].as_str() < made["delete_on"].as_str(),
        "90 days were the default"
    );
    keeps.settles();
    keeps.computer.result(&["bucket", "rm", "one"]);
    keeps.agrees();
}

#[test]
fn a_cleaning_that_is_killed_has_deleted_nothing_that_nobody_saw() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    cloud.put_by_hand(&place, "old", "one");
    cloud.pass_time(super::DAY * 3);
    cloud.put_by_hand(&place, "new", "two");
    let clean = ["bucket", "clean", "one", "--older-than", "2d", "--yes"];
    drop(keeps.computer.until("keep.files-checked", &clean));
    assert_eq!(keeps.files("one"), ["new", "old"]);
    let said = keeps.computer.run(&clean);
    assert!(said.status.success(), "{}", text(&said.stderr));
    assert_eq!(keeps.files("one"), ["new"]);
}

/// The timer that ends the server is out of its disk while the disk is copied. Whenever the program dies, the server
/// still ends in time, and the next run puts the timer back.
#[test]
fn a_snapshot_that_is_killed_at_any_step_leaves_the_server_its_end() {
    let steps = [
        "keep.recorded",
        "keep.proof-written",
        "keep.end-hidden",
        "keep.asked",
        "keep.id-written",
        "keep.end-shown",
        "keep.ready",
    ];
    for (step, somebody_comes) in steps
        .iter()
        .flat_map(|step| [(*step, true), (*step, false)])
    {
        let keeps = Keeps::new();
        let cloud = keeps.computer.cloud();
        cloud.end_by_timers_inside();
        keeps.computer.up("demo", &["--for", "2h"]);
        let snapshot = ["snapshot", "make", "demo", "--name", "disk", "--yes"];
        drop(keeps.computer.until(step, &snapshot));
        if somebody_comes {
            cloud.pass_time(LATE);
            keeps.settles();
            keeps.agrees();
            let id = &cloud.left()[0].id;
            let units = cloud
                .server_folder(id)
                .expect("a folder")
                .join("root/etc/systemd/system");
            let units = std::fs::read_dir(units).expect("read").flatten();
            let has_end = units
                .map(|one| one.file_name().to_string_lossy().into_owned())
                .any(|name| name.starts_with("anyrig-end-"));
            assert!(has_end, "{step}: its timer is back on its disk");
        }
        cloud.pass_time(SignedDuration::from_hours(3));
        assert_eq!(cloud.left(), [], "{step}: the server ended by itself");
        for one in keeps.open("snapshot") {
            keeps.computer.run(&[
                "snapshot",
                "rm",
                one["id"].as_str().expect("an ID"),
                "--yes",
            ]);
        }
        keeps.settles();
        keeps.agrees();
        assert_eq!(cloud.kept_left(), [] as [String; 0], "{step}");
    }
}

/// The disk without its timer: a server from it would turn itself off at its first boot.
#[test]
fn a_server_from_a_snapshot_has_an_end_of_its_own_and_no_old_one() {
    let keeps = Keeps::new();
    let cloud = keeps.computer.cloud();
    cloud.end_by_timers_inside();
    keeps.computer.up("demo", &["--for", "2h"]);
    let made = keeps
        .computer
        .result(&["snapshot", "make", "demo", "--name", "disk"]);
    assert_eq!(made["state"], "ready", "{made}");
    keeps.computer.result(&["down", "demo"]);
    let again = keeps
        .computer
        .up("again", &["--from", "disk", "--for", "1h"]);
    let said = keeps.computer.run(&["exec", "again", "--", "true"]);
    assert!(said.status.success(), "{}", text(&said.stderr));
    let servers = keeps.computer.result(&["ps"]);
    assert_eq!(servers["servers"][0]["id"], json!(again));
    cloud.pass_time(SignedDuration::from_hours(2));
    assert_eq!(cloud.left(), []);
}
