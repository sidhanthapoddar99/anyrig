//! Copies between a bucket and a server or this computer: whole or not there, nothing that bills unseen, and no word
//! of a server that is taken for more than it is.

use std::fs;

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::json;

use super::{Keeps, LARGE, interrupt};
use crate::computer::{CONFIG, text, write_config};

impl Keeps {
    fn pieces(&self) -> usize {
        self.computer.cloud().open_pieces()
    }

    /// The bucket counts as what lies in it.
    #[track_caller]
    fn counts_as(&self, bytes: u64) {
        let open = self.open("bucket");
        assert_eq!(open[0]["counts_as"], json!(bytes), "{}", open[0]);
    }
}

#[test]
fn a_copy_that_is_killed_at_any_step_leaves_no_pieces_that_bill() {
    for step in [
        "keep.copy-counted",
        "keep.pieces-begun",
        "keep.pieces-joined",
    ] {
        let keeps = Keeps::new();
        keeps.make("one", &[]);
        keeps.computer.result(&["bucket", "show", "one"]);
        keeps.counts_as(0);
        let from = keeps.write_large("data/model");
        let copy = ["bucket", "copy", &from, "bucket:one/model", "--yes"];
        drop(keeps.computer.until(step, &copy));
        // Until somebody has looked it counts as all that could have come.
        keeps.counts_as(LARGE);
        assert_eq!(keeps.pieces(), usize::from(step == "keep.pieces-begun"));
        keeps.settles();
        assert_eq!(keeps.pieces(), 0, "{step}");
        let is_there = step == "keep.pieces-joined";
        keeps.counts_as(if is_there { LARGE } else { 0 });
        // Once more, whatever was left. A file that nobody has checked is not taken for the same one.
        let again = keeps.computer.run(&[&copy[..], &["--replace"]].concat());
        assert!(again.status.success(), "{}", text(&again.stderr));
        keeps.counts_as(LARGE);
    }
}

/// The dropping itself can be killed too. The next run drops them once more, and what is gone already is no error.
#[test]
fn pieces_whose_dropping_was_killed_are_dropped_by_the_next_run() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write_large("data/model");
    let copy = ["bucket", "copy", &from, "bucket:one/model", "--yes"];
    drop(keeps.computer.until("keep.pieces-begun", &copy));
    let next = ["bucket", "make", "two", "--yes"];
    drop(keeps.computer.until("keep.pieces-dropped", &next));
    keeps.settles();
    assert_eq!(keeps.pieces(), 0);
    keeps.counts_as(0);
}

#[test]
fn a_stop_during_a_large_file_drops_its_pieces_at_once() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write_large("data/model");
    let copy = ["bucket", "copy", &from, "bucket:one/model", "--yes"];
    let said = interrupt(keeps.computer.until("keep.pieces-begun", &copy));
    assert_eq!(
        said.status.code(),
        Some(i32::from(Cause::Stopped.exit_code())),
        "{}",
        text(&said.stderr)
    );
    assert_eq!(keeps.pieces(), 0);
    assert_eq!(keeps.files("one"), [] as [String; 0]);
    keeps.counts_as(0);
}

#[test]
fn a_fetch_that_is_killed_leaves_nothing_under_the_name_and_can_be_asked_for_again() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write("data/a", "text");
    let folder = keeps.here("data").to_str().expect("text").to_owned();
    keeps
        .computer
        .result(&["bucket", "copy", &folder, "bucket:one/data"]);
    let to = keeps.here("back").to_str().expect("text").to_owned();
    let fetch = ["bucket", "copy", "bucket:one/data", &to, "--yes"];
    drop(keeps.computer.until("keep.copy-fetched", &fetch));
    assert!(!keeps.here("back").exists());
    assert!(keeps.computer.run(&fetch).status.success());
    assert_eq!(
        fs::read(keeps.here("back/a")).expect("read"),
        fs::read(from).expect("read")
    );
    // A second one never writes over the first.
    keeps.computer.refused(&fetch, Cause::CopyBroken);
}

/// Each of the two alone has room, and both together begin another GiB, which the cap has no room for.
#[test]
fn of_two_copies_at_once_only_one_gets_the_last_room_of_a_cap() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    cloud.put_large_by_hand(&place, "before", (1 << 30) - LARGE - 1);
    keeps.computer.result(&["bucket", "show", "one"]);
    write_config(&keeps.computer, &CONFIG.replace("day = 10", "month = 0.08"));
    let from = keeps.write_large("data/model");
    let first = ["bucket", "copy", &from, "bucket:one/first", "--yes"];
    let second = ["bucket", "copy", &from, "bucket:one/second", "--yes"];
    let paused = keeps.computer.until("keep.copy-counted", &first);
    keeps.computer.refused(&second, Cause::CapReached);
    let said = paused.finish();
    assert!(said.status.success(), "{}", text(&said.stderr));
    keeps.computer.refused(&second, Cause::CapReached);
    let shown = keeps.computer.result(&["bucket", "show", "one"]);
    let folders = shown["folders"].as_array().expect("a list").iter();
    let names: Vec<_> = folders.map(|one| one["name"].clone()).collect();
    assert_eq!(names, ["", "first"], "{shown}");
    keeps.counts_as((1 << 30) - 1);
}

/// Where the provider holds an address to one content, nothing else gets in. Where it cannot, the file is read back
/// and does not count as copied.
#[test]
fn another_file_than_the_one_that_was_announced_is_never_called_copied() {
    for is_held in [true, false] {
        let keeps = Keeps::new();
        let cloud = keeps.computer.cloud();
        if !is_held {
            cloud.hold_no_address();
        }
        keeps.make("one", &[]);
        keeps.computer.up("demo", &[]);
        let write = "mkdir out && echo text >out/a";
        keeps
            .computer
            .result_of(&["exec", "demo", "--", "sh", "-c", write]);
        let copy = [
            "bucket",
            "copy",
            "server:demo:out",
            "bucket:one/out",
            "--yes",
        ];
        cloud.make_trouble(Operation::FileLink, Trouble::AnotherFile);
        let (code, answer) = keeps.computer.json(&copy);
        assert_eq!(code, i32::from(Cause::CopyBroken.exit_code()), "{answer}");
        assert_eq!(keeps.files("one").len(), usize::from(!is_held), "{answer}");
        if is_held {
            continue;
        }
        let message = answer["error"]["message"].as_str().expect("text");
        assert!(message.contains("out/a"), "{message}");
        // It is not known by the hash that the server said, so nothing takes it for the same file.
        keeps.computer.refused(&copy, Cause::InTheWay);
        let copied = keeps.computer.result(&[&copy[..], &["--replace"]].concat());
        assert_eq!((&copied["files"], &copied["same"]), (&json!(1), &json!(0)));
        let place = keeps.place("bucket", "one");
        assert_eq!(cloud.files_in(&place)["out/a"], b"text\n");
    }
}

/// A server that somebody broke into can say anything about its files. So its word counts for its own next copy, and
/// not for the same file from this computer.
#[test]
fn the_word_of_a_server_counts_only_for_that_server() {
    let keeps = Keeps::new();
    keeps.computer.cloud().hold_no_address();
    keeps.make("one", &[]);
    keeps.computer.up("demo", &[]);
    let write = "mkdir out && printf text >out/a";
    keeps
        .computer
        .result_of(&["exec", "demo", "--", "sh", "-c", write]);
    let copy = [
        "bucket",
        "copy",
        "server:demo:out",
        "bucket:one/out",
        "--yes",
    ];
    keeps.computer.result(&copy);
    assert_eq!(keeps.computer.result(&copy)["same"], 1);
    keeps.write("out/a", "text");
    let folder = keeps.here("out").to_str().expect("text").to_owned();
    let here = ["bucket", "copy", &folder, "bucket:one/out", "--yes"];
    keeps.computer.refused(&here, Cause::InTheWay);
    keeps.computer.result(&[&here[..], &["--replace"]].concat());
    // What this computer sent itself counts for everybody.
    assert_eq!(keeps.computer.result(&here)["same"], 1);
    assert_eq!(keeps.computer.result(&copy)["same"], 1);
}

#[test]
fn an_address_that_has_run_out_breaks_the_copy_and_is_never_shown() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write("data/a", "text");
    let cloud = keeps.computer.cloud();
    cloud.make_trouble(Operation::FileLink, Trouble::RunsOut);
    let said = keeps
        .computer
        .run(&["bucket", "copy", &from, "bucket:one/a", "--yes"]);
    assert_eq!(
        said.status.code(),
        Some(i32::from(Cause::CopyBroken.exit_code()))
    );
    let words = text(&said.stderr);
    assert!(
        !words.contains("127.0.0.1") && !words.contains("link"),
        "{words}"
    );
    assert_eq!(keeps.files("one"), [] as [String; 0]);
}

/// Only the machine that has them can tell the two apart.
#[test]
fn a_folder_with_one_file_of_its_own_name_is_no_file() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let file = keeps.write("data/data", "text");
    let folder = keeps.here("data").to_str().expect("text").to_owned();
    for (from, to) in [(&file, "bucket:one/file"), (&folder, "bucket:one/folder")] {
        keeps.computer.result(&["bucket", "copy", from, to]);
    }
    assert_eq!(keeps.files("one"), ["file/data", "folder/data"]);
}

/// Somebody opened the bucket in the provider's own console, after anyrig had made it.
#[test]
fn nothing_goes_into_or_out_of_a_bucket_that_others_can_read() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let from = keeps.write("data/a", "text");
    keeps
        .computer
        .result(&["bucket", "copy", &from, "bucket:one"]);
    let place = keeps.place("bucket", "one");
    keeps.computer.cloud().open_to_all(&place);
    let to = keeps.here("back").to_str().expect("text").to_owned();
    for words in [
        ["bucket", "copy", &from, "bucket:one/b", "--yes"],
        ["bucket", "copy", "bucket:one/a", &to, "--yes"],
    ] {
        let why = keeps.computer.refused(&words, Cause::NotPrivate);
        assert!(why["fix"].as_str().expect("text").contains(&place), "{why}");
    }
    assert_eq!(keeps.files("one"), ["a"]);
    // It costs money all the same, so it can still be deleted.
    keeps
        .computer
        .result(&["bucket", "rm", "one", "--files", "1"]);
}

/// Whichever way they go, and also when a server has them.
#[test]
fn no_file_with_secrets_goes_into_a_bucket_or_out_of_it() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    keeps.computer.up("demo", &[]);
    let write = "mkdir out && echo x >out/a && echo s >out/.env && echo t >out/.env.example";
    keeps
        .computer
        .result_of(&["exec", "demo", "--", "sh", "-c", write]);
    let copied = keeps
        .computer
        .result(&["bucket", "copy", "server:demo:out", "bucket:one/out"]);
    assert_eq!(copied["left_out"], json!([".env"]));
    assert_eq!(keeps.files("one"), ["out/.env.example", "out/a"]);

    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    cloud.put_by_hand(&place, "out/deep/.env.local", "secret");
    let to = keeps.here("back").to_str().expect("text").to_owned();
    let copied = keeps
        .computer
        .result(&["bucket", "copy", "bucket:one/out", &to]);
    assert_eq!(copied["left_out"], json!(["out/deep/.env.local"]));
    assert!(!keeps.here("back/deep").exists());
    // Named itself it goes nowhere either.
    let alone = keeps.write("alone/.env", "secret");
    keeps.computer.refused(
        &["bucket", "copy", &alone, "bucket:one/x", "--yes"],
        Cause::NotFound,
    );
}
