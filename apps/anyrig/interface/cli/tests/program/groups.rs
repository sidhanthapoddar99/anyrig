//! `anyrig up --count`: several servers of one kind under one label, started together and ended together.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::{
    computer::{CONFIG, Computer, text, wait, write_config},
    stopped::{signal, stopped_code},
};

const THREE: [&str; 7] = ["up", "--type", "t3.small", "--name", "demo", "--count", "3"];
/// Room for two servers of the four hours that the config gives, at 1.44 each.
const FOR_TWO: &str = "day = 3";

fn with_room_for_two() -> Computer {
    let computer = Computer::ready();
    write_config(&computer, &CONFIG.replace("day = 10", FOR_TWO));
    computer
}

fn names(answer: &Value) -> Vec<&str> {
    let servers = answer["servers"].as_array().expect("a list").iter();
    servers
        .map(|one| one["name"].as_str().expect("a name"))
        .collect()
}

#[test]
pub(crate) fn a_whole_life_of_a_group() {
    let computer = Computer::ready();
    let words = [&THREE[..], &["--key", "k", "--label", "kind=ci"]].concat();
    let plan = computer.result(&[&words[..], &["--dry-run"]].concat());
    assert_eq!(
        (&plan["outcome"], &plan["id"]),
        (&json!("planned"), &Value::Null)
    );
    assert_eq!(plan["most_they_can_cost"], 4_320_000);
    assert_eq!(computer.cloud().starts(), 0);

    let started = computer.result(&words);
    assert_eq!(names(&started), ["demo-1", "demo-2", "demo-3"]);
    assert_eq!(started["price_per_hour"], 3 * 360_000);
    assert_eq!(started["most_they_can_cost"], plan["most_they_can_cost"]);
    assert_eq!(started["caps"][0]["left"], 10_000_000 - 4_320_000);
    for one in started["servers"].as_array().expect("a list") {
        assert_eq!(one["labels"], json!({"group": "demo", "kind": "ci"}));
        assert_eq!(one["group"]["id"], started["id"]);
        assert_ne!(one["proved_end"], Value::Null);
    }

    // The answer was lost, and the same words give the same three.
    let again = computer.result(&words);
    assert_eq!(again["outcome"], "reused");
    assert_eq!(names(&again), names(&started));
    assert_eq!(computer.cloud().starts(), 3);

    the_label_ends_all_of_them(&computer);
}

/// Each is confirmed by itself, and one that fails holds up no other.
fn the_label_ends_all_of_them(computer: &Computer) {
    computer.refused(&["down", "--label", "group=demo", "--yes"], Cause::Usage);
    let down = ["down", "--label", "group=demo", "--many"];
    computer
        .cloud()
        .make_trouble(Operation::End, Trouble::NotAllowed);
    let (code, answer) = computer.json(&down);
    assert_eq!(code, i32::from(Cause::NotAllowed.exit_code()));
    let says = answer["error"]["message"].as_str().expect("text");
    assert!(says.contains("is not confirmed as gone"), "{says}");
    assert_eq!(says.matches("is gone").count(), 2, "{says}");
    if computer.tether.is_some() {
        // The service beside it ends the last one, sooner or later than anybody can look.
        let is_over = || computer.cloud().left().is_empty().then_some(());
        return wait("the service ends it", is_over);
    }
    assert_eq!(computer.cloud().left().len(), 1);
    computer.result(&down);
    assert_eq!(computer.cloud().left(), []);
}

#[test]
fn a_person_reads_what_starts_and_what_did_not() {
    let computer = with_room_for_two();
    let output = computer.run(&[&THREE[..], &["--yes"]].concat());
    let said = text(&output.stderr);
    let full = i32::from(Cause::CapReached.exit_code());
    assert_eq!(output.status.code(), Some(full), "{said}");
    assert!(said.contains("Only 2 of 3 servers have room"), "{said}");
    assert_eq!(computer.cloud().starts(), 0, "never two of three by itself");

    let output = computer.run(&[&THREE[..], &["--yes", "--at-least", "2"]].concat());
    let said = text(&output.stdout);
    assert!(output.status.success(), "{}", text(&output.stderr));
    for line in [
        "Servers           demo-1 and demo-2",
        "Price             $0.72/h for both",
        "Most it can cost  $2.88 for both",
        "2 of 3 servers were started: demo-1 and demo-2.",
        "End them sooner: anyrig down --label group=demo --many",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    assert_eq!(computer.cloud().left().len(), 2);
}

/// The file of the project takes its own part of the room, for all of them together.
#[test]
fn the_cap_of_a_project_counts_for_the_whole_group() {
    let computer = Computer::ready();
    computer.project("name = \"loom\"\nproviders = [\"fake\"]\n\n[caps]\nday = 3\n");
    computer.refused(&[&THREE[..], &["--yes"]].concat(), Cause::CapReached);
    let answer = computer.result(&[&THREE[..], &["--at-least", "1"]].concat());
    assert_eq!(names(&answer), ["demo-1", "demo-2"]);
    assert_eq!(answer["why_not_all"]["cause"], "cap-reached");
}

#[test]
fn a_number_without_sense_is_refused() {
    let computer = Computer::ready();
    for words in [
        &["--count", "0"][..],
        &["--count", "51"],
        &["--count", "2", "--at-least", "3"],
        &["--count", "2", "--at-least", "0"],
        &["--at-least", "1"],
    ] {
        let words = [&THREE[..5], words].concat();
        computer.refused(&words, Cause::Usage);
    }
    assert_eq!(computer.cloud().starts(), 0);
}

#[test]
pub(crate) fn ctrl_c_ends_the_whole_group() {
    let computer = Computer::ready();
    let paused = computer.until("start.pending", &[&THREE[..], &["--yes"]].concat());
    signal(&paused, Signal::INT);
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), stopped_code(), "{said}");
    assert_eq!(computer.cloud().left(), [], "{said}");
    assert_eq!(computer.result(&["status"])["open_servers"], 0);
}

/// Also one that would do with fewer: whoever asks for it cannot know what the silent server still costs.
#[test]
fn while_the_provider_gives_no_answer_none_of_a_group_starts() {
    let computer = Computer::ready();
    computer.up("other", &[]);
    let cloud = computer.cloud();
    let quiet = cloud.left()[0].id.clone();
    cloud.keep_quiet_about(&quiet, true);
    let words = [&THREE[..], &["--at-least", "1", "--key", "k", "--yes"]].concat();
    let error = computer.refused(&words, Cause::Unreachable);
    let says = error["message"].as_str().expect("text");
    assert!(says.contains("so nothing was changed"), "{says}");
    assert_eq!(cloud.starts(), 1);
    assert_eq!(computer.result(&["ps"])["open_servers"], 1);

    // The others of a group end all the same, and only the silent one is left.
    cloud.keep_quiet_about(&quiet, false);
    assert_eq!(names(&computer.result(&words)).len(), 3);
    cloud.keep_quiet_about(&quiet, true);
    let down = computer.result(&["down", "--label", "group=demo", "--many"]);
    assert_eq!(down["servers"].as_array().map(Vec::len), Some(3));
    let left = cloud.left();
    assert_eq!((left.len(), &left[0].id), (1, &quiet));
}

/// Only a person asks for a second start, so none is made again. The word comes from each of them, and it is one word.
#[test]
fn too_many_requests_to_a_group_start_nothing_again_and_count_once() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.count();
    for _ in 0..3 {
        cloud.make_trouble(Operation::Start, Trouble::TooManyRequests);
    }
    let (code, refused) = computer.json(&THREE);
    assert_eq!(code, i32::from(Cause::RateLimited.exit_code()), "{refused}");
    // The others may hear of the first refusal before they go out, and then they do not.
    let asked = cloud.calls(Operation::Start);
    assert!((1..=3).contains(&asked), "{asked}: {refused}");
    cloud.forget_troubles();
    assert_eq!(cloud.left(), []);
    let answers = std::fs::read_dir(computer.home().join("answers")).expect("a folder");
    let mut paces = answers
        .map(|one| one.expect("a file").path())
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("pace-"))
        });
    let pace = std::fs::read(paces.next().expect("it was told")).expect("read");
    let pace: Value = serde_json::from_slice(&pace).expect("JSON");
    // Each word that counts doubles the pause, so three would make it four seconds.
    assert!(pace["pause"].as_u64().expect("a number") < 4_000, "{pace}");
    // Nothing of it stays set aside, so all of them have room when the person asks again.
    let started = computer.result(&THREE);
    assert_eq!(names(&started).len(), 3);
    assert_eq!(started["caps"][0]["left"], 10_000_000 - 4_320_000);
}
