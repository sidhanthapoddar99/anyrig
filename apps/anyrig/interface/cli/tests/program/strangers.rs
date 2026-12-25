//! A provider that rents the machines of strangers as containers: what a person hears and agrees to, what a program
//! is refused, and what `anyrig ps` says of a rental that does not end by itself.

use std::fs;

use anyrig_fake::Market;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, text, wait, watched},
    jobs::{computer, job},
    pty::Pty,
};

const SIZE: (u16, u16) = (160, 50);
const ASKS: &str = "Type y for yes: ";
const WHOSE: &str = "belongs to somebody whom you do not know";
const UP: [&str; 5] = ["up", "--type", "t3.small", "--name", "demo"];

fn with_src() -> Computer {
    let computer = computer();
    computer.cloud().be_a_market(Market::default());
    computer
}

fn at_a_terminal(computer: &Computer, words: &[&str]) -> Pty {
    Pty::start(&computer.command(words), SIZE, true)
}

/// The words of the job without its yes, for a person.
fn asked(script: &str) -> Vec<&str> {
    let words = job(script).into_iter();
    words.filter(|word| *word != "--yes").collect()
}

#[test]
fn each_plan_says_that_the_machine_is_a_strangers() {
    let computer = with_src();
    let group = [&UP[..], &["--count", "3"]].concat();
    for words in [&UP[..], &group, &["run", "--type", "t3.small"]] {
        let mut words = [words, &["--dry-run"]].concat();
        if words[0] == "run" {
            words.extend(["--", "true"]);
        }
        let output = computer.run(&words);
        let said = [text(&output.stdout), text(&output.stderr)].concat();
        assert!(
            said.contains("a machine of a stranger, who can read"),
            "{said}"
        );
    }
}

/// Nobody is there to agree, and a server that may not get its files would cost money for nothing.
#[test]
fn a_program_sends_no_folder_that_nobody_agreed_to() {
    let computer = with_src();
    let output = computer.run(&job("cat in"));
    let said = text(&output.stderr);
    let code = i32::from(Cause::NotOptedIn.exit_code());
    assert_eq!(output.status.code(), Some(code), "{said}");
    assert!(said.contains("nobody has agreed yet"), "{said}");
    assert!(said.contains("nothing was started"), "{said}");
    let (_, answer) = computer.json_of(&job("cat in"));
    assert_eq!(answer["error"]["cause"], Cause::NotOptedIn.name());
    let cloud = computer.cloud();
    assert_eq!(cloud.starts(), 0);
    let plan = computer.result(&[&UP[..], &["--dry-run"]].concat());
    assert_eq!(plan["caps"][0]["left"], 10_000_000 - 1_440_000, "{plan}");

    // Without a folder there is nothing to agree to.
    let plain = ["run", "--type", "t3.small", "--yes", "--", "echo", "hello"];
    let output = computer.run(&plain);
    assert_eq!(text(&output.stdout), "hello\n", "{}", text(&output.stderr));
    assert_eq!((cloud.starts(), cloud.left().len()), (1, 0));

    computer.up("demo", &[]);
    let refused = computer.refused(&["push", "demo", "src"], Cause::NotOptedIn);
    let why = refused["message"].as_str().expect("words");
    assert!(why.contains("nothing was sent"), "{why}");
    // The word for this one copy is no yes for the next one.
    let sent = computer.result(&["push", "demo", "src", "--yes"]);
    assert_eq!(sent["files"], 1);
    computer.refused(&["push", "demo", "src"], Cause::NotOptedIn);
}

/// A bucket is no way around the question. Its files are the person's too.
#[test]
fn files_of_a_bucket_go_to_a_stranger_only_when_somebody_agreed() {
    let computer = with_src();
    let cloud = computer.cloud();
    let _links = cloud.answer_links();
    computer.result(&["bucket", "make", "one"]);
    computer.result(&["bucket", "copy", "src", "bucket:one/src"]);
    computer.up("demo", &[]);
    let copy = ["bucket", "copy", "bucket:one/src", "server:demo:in"];
    let (code, answer) = computer.json(&copy);
    assert_eq!(code, i32::from(Cause::NotOptedIn.exit_code()), "{answer}");
    let why = answer["error"]["message"].as_str().expect("words");
    assert!(why.contains("nothing was copied"), "{why}");
    let sent = computer.result(&[&copy[..], &["--yes"]].concat());
    assert_eq!(sent["files"], 1);
    // Back into the bucket and to this computer there is nothing to agree to.
    computer.result(&["bucket", "copy", "server:demo:in", "bucket:one/back"]);
    computer.result(&["bucket", "copy", "bucket:one/back", "back"]);

    let copy = ["bucket", "copy", "bucket:one/src", "server:demo:again"];
    let mut pty = at_a_terminal(&computer, &copy);
    pty.wait_for(WHOSE, 0);
    pty.wait_for(ASKS, 0);
    pty.write("y\r");
    assert!(pty.ended().success(), "{}", pty.text());
    // The yes is kept for this bucket, and for no other one.
    let copy = ["bucket", "copy", "bucket:one/src", "server:demo:third"];
    computer.result(&copy);
}

#[test]
fn a_person_is_asked_once_for_a_folder_and_before_anything_starts() {
    let computer = with_src();
    let cloud = computer.cloud();
    let words = asked("mkdir out; cp in out");
    let mut pty = at_a_terminal(&computer, &words);
    pty.wait_for(WHOSE, 0);
    pty.write("n\r");
    pty.ended();
    pty.wait_for("nothing was started", 0);
    assert_eq!(cloud.starts(), 0);

    let mut pty = at_a_terminal(&computer, &words);
    pty.wait_for(WHOSE, 0);
    pty.wait_for(ASKS, 0);
    let seen = pty.text().len();
    pty.write("y\r");
    pty.wait_for(ASKS, seen);
    assert_eq!(cloud.starts(), 0, "that was no yes to the cost");
    pty.write("y\r");
    assert!(pty.ended().success(), "{}", pty.text());
    assert_eq!((cloud.starts(), cloud.left().len()), (1, 0));

    // From now on a program may do it too, for one server, for a job and for each of a group.
    fs::remove_dir_all(computer.work().join("out")).expect("it came back");
    let output = computer.run(&job("mkdir out; cp in out"));
    assert!(output.status.success(), "{}", text(&output.stderr));
    let group = [&UP[..], &["--count", "2"]].concat();
    let group = computer.result(&group);
    for one in group["servers"].as_array().expect("a group") {
        let id = one["id"].as_str().expect("an ID");
        assert_eq!(computer.result(&["push", id, "src"])["files"], 1);
    }
    // Another folder is another question.
    fs::create_dir(computer.work().join("other")).expect("made");
    fs::write(computer.work().join("other/key"), "it").expect("written");
    let one = group["servers"][0]["id"].as_str().expect("an ID");
    computer.refused(&["push", one, "other"], Cause::NotOptedIn);
}

/// What `anyrig ps` says of its one server, for a program and for a person.
fn problem(computer: &Computer) -> Option<(Value, String)> {
    let now = computer.result(&["ps"]);
    let one = now["problems"].as_array()?.first()?.clone();
    let words = text(&computer.run(&["ps"]).stdout).to_owned();
    Some((one, words))
}

#[test]
fn a_rental_that_stands_still_is_named_while_it_costs_money() {
    let computer = watched(with_src);
    let cloud = computer.cloud();
    let id = computer.up("demo", &["--for", "4h"]);
    let there = cloud.left()[0].id.clone();
    assert_eq!(problem(&computer), None);
    cloud.pause(&there, true);
    cloud.pass_time(SignedDuration::from_mins(20));
    let (one, words) = wait("the service sees it", || problem(&computer));
    assert_eq!(one["server"], json!(id));
    let fix = one["fix"].as_str().expect("a fix");
    assert!(fix.contains(&format!("anyrig down {id}")), "{one}");
    for part in ["▲ not running", "does not run any more", "anyrig down"] {
        assert!(words.contains(part), "{part}: {words}");
    }
    assert_eq!(cloud.left().len(), 1, "its files are still there");
    // Once it runs again, nobody has to do anything.
    cloud.pause(&there, false);
    cloud.pass_time(SignedDuration::from_mins(20));
    wait("it runs again", || {
        problem(&computer).is_none().then_some(())
    });
    computer.result(&["down", &id, "--yes"]);
    assert_eq!(cloud.left(), []);
}

/// Nobody watches here, so nothing ends it from outside, and it goes on asking its provider.
#[test]
fn a_rental_whose_end_was_not_taken_should_have_ended_and_says_so() {
    let computer = with_src();
    let cloud = computer.cloud();
    let id = computer.up("demo", &["--for", "1h"]);
    let there = cloud.left()[0].id.clone();
    cloud.refuse_calls(&there, true);
    cloud.pass_time(SignedDuration::from_mins(75));
    wait("it asks again and again", || {
        (cloud.times_asked(&there) > 1).then_some(())
    });
    let (one, words) = problem(&computer).expect("a problem");
    assert_eq!(one["server"], json!(id));
    for part in ["▲ past its end", "should have ended 15m ago", "anyrig down"] {
        assert!(words.contains(part), "{part}: {words}");
    }
    computer.result(&["down", &id, "--yes"]);
    assert_eq!(cloud.left(), []);
    assert_eq!(problem(&computer), None);
}

/// The rental runs on, and its provider moved the door to it. Each command finds the new one.
#[test]
fn every_command_goes_to_the_address_that_the_rental_has_now() {
    let computer = with_src();
    let id = computer.up("demo", &[]);
    let config = computer.home().join("keys").join(&id).join("ssh-config");
    let moves = || {
        let now = fs::read_to_string(&config).expect("read");
        let lines = now.lines().map(|line| {
            if line.trim_start().starts_with("Port ") {
                "Port 9"
            } else {
                line
            }
        });
        let old = lines.collect::<Vec<_>>().join("\n") + "\n";
        assert_ne!(old, now);
        fs::write(&config, old).expect("written");
        computer.doors.as_ref().expect("doors").cut();
    };
    moves();
    let sent = computer.result(&["push", "demo", "src", "--yes"]);
    assert_eq!(sent["files"], 1);
    moves();
    let output = computer.run(&["exec", "demo", "--", "echo", "hello"]);
    assert_eq!(text(&output.stdout), "hello\n", "{}", text(&output.stderr));
    moves();
    let got = computer.result(&["pull", "demo", "in", "back"]);
    assert_eq!(got["files"], 1);
}

/// A fleet would send the folder to each of its servers, also to those that come later.
#[test]
fn a_fleet_sends_no_folder_that_nobody_agreed_to() {
    let computer = with_src();
    let words = [
        "fleets",
        "start",
        "bench",
        "--type",
        "t3.small",
        "--count",
        "2",
        "--max-usd",
        "5",
        "--each",
        "--push",
        "src",
        "--yes",
        "--json",
        "--",
        "true",
    ];
    let (_, answer) = computer.json_of(&words);
    assert_eq!(
        answer["error"]["cause"],
        Cause::NotOptedIn.name(),
        "{answer}"
    );
    assert_eq!(computer.cloud().starts(), 0);
}
