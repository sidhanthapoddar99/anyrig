//! Ctrl+C in the middle of a start or an end, at every step that there is.

use std::{
    io::{BufRead, BufReader},
    time::{Duration, Instant},
};

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::Value;

use crate::computer::{Computer, Paused, text, wait};

const UP: [&str; 6] = ["up", "--type", "t3.small", "--name", "demo", "--yes"];

pub(crate) fn signal(paused: &Paused, signal: Signal) {
    let id = i32::try_from(paused.process.id()).expect("an ID");
    kill_process(Pid::from_raw(id).expect("an ID"), signal).expect("told");
}

/// Reads what it says beside its answer until these words come.
fn heard(paused: &mut Paused, words: &str) {
    let mut lines = BufReader::new(paused.process.stderr.as_mut().expect("piped")).lines();
    let found = lines.any(|line| line.expect("text").contains(words));
    assert!(found, "it ended and never said {words:?}");
}

pub(crate) fn stopped_code() -> Option<i32> {
    Some(i32::from(Cause::Stopped.exit_code()))
}

#[test]
pub(crate) fn ctrl_c_ends_what_was_started_at_every_step() {
    for (step, asked) in [
        ("up.agreed", 0),
        ("start.recorded", 0),
        ("start.proof-written", 0),
        ("start.keys-made", 0),
        ("start.asked", 1),
        ("start.id-written", 1),
        ("start.pending", 1),
        ("start.answered", 1),
        ("start.marked", 1),
        ("start.proved", 1),
    ] {
        let computer = Computer::ready();
        let mut paused = computer.until(step, &UP);
        if step == "up.agreed" {
            // Nothing is watched for yet, and nothing was started, so it ends at once.
            signal(&paused, Signal::INT);
            let (status, _) = paused.ends();
            assert_eq!(status.code(), None);
        } else {
            signal(&paused, Signal::INT);
            heard(&mut paused, "What was started is ended first");
            let output = paused.finish();
            let said = text(&output.stderr);
            assert_eq!(output.status.code(), stopped_code(), "{step}: {said}");
            let says = if asked == 0 {
                "nothing was started"
            } else {
                "nothing of it is left"
            };
            assert!(said.contains(says), "{step}: {said}");
        }
        assert_eq!(computer.cloud().starts(), asked, "{step}");
        assert_eq!(computer.cloud().left(), [], "{step}");
        let now = computer.result(&["status"]);
        assert_eq!(now["open_servers"], 0, "{step}");
        // Nothing is left to settle either.
        let started = computer.result(&["up", "--type", "t3.small"]);
        assert_eq!(started["settled"], serde_json::json!([]), "{step}");
    }
}

#[test]
fn the_other_ways_to_stop_a_program_do_the_same() {
    for by in [Signal::TERM, Signal::HUP] {
        let computer = Computer::ready();
        let mut paused = computer.until("start.pending", &UP);
        // It ends the server at once, and does not wait for a proof that nobody needs any more.
        computer
            .cloud()
            .make_trouble(Operation::ProveEnd, Trouble::Offline);
        signal(&paused, by);
        heard(&mut paused, "What was started is ended first");
        assert_eq!(paused.finish().status.code(), stopped_code());
        assert_eq!(computer.cloud().left(), []);
    }
}

/// As under `nohup`, where a person wants the work to go on.
#[cfg(target_os = "linux")]
#[test]
fn a_closed_terminal_that_is_to_be_ignored_stops_nothing() {
    let computer = Computer::ready();
    let paused = computer.until_told("--ignore-signal=HUP", "start.pending", &UP);
    signal(&paused, Signal::HUP);
    let output = paused.finish();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(computer.cloud().left().len(), 1);
    computer.result(&["down", "demo"]);
}

#[test]
fn a_second_ctrl_c_stops_at_once_and_the_next_start_settles_it() {
    let computer = Computer::ready();
    let mut paused = computer.until("start.asked", &UP);
    signal(&paused, Signal::INT);
    heard(&mut paused, "What was started is ended first");
    signal(&paused, Signal::INT);
    let (status, output) = paused.ends();
    assert_eq!(status.code(), stopped_code());
    let id = computer.result(&["ps"])["servers"][0]["id"].clone();
    let id = id.as_str().expect("an ID");
    let said = text(&output.stderr);
    assert!(
        said.contains(&format!("server {id} may still run and cost money")),
        "{said}"
    );
    assert!(
        said.contains("anyrig settles it before its next start"),
        "{said}"
    );
    assert!(said.contains(&format!("anyrig down {id}")), "{said}");
    assert_eq!(computer.cloud().left().len(), 1);

    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["settled"][0]["id"], id);
    assert_eq!(started["settled"][0]["outcome"], "ended");
    assert_eq!(computer.cloud().left().len(), 1);
}

#[test]
fn an_end_that_fails_after_ctrl_c_is_said_and_not_hidden() {
    let computer = Computer::ready();
    let mut paused = computer.until("start.pending", &UP);
    let cloud = computer.cloud();
    cloud.make_trouble(Operation::End, Trouble::NotAllowed);
    signal(&paused, Signal::INT);
    heard(&mut paused, "What was started is ended first");
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(i32::from(Cause::CannotTell.exit_code())),
        "{said}"
    );
    let id = cloud.left()[0].tag.as_ref().expect("a tag").to_string();
    assert!(
        said.contains(&format!("server {id} may still run and cost money")),
        "{said}"
    );
    assert!(said.contains(&format!("anyrig down {id}")), "{said}");
    computer.result(&["down", &id]);
    assert_eq!(cloud.left(), []);
}

/// A program that reads JSON gets its one answer, and nothing beside it.
#[test]
fn a_program_that_is_stopped_gets_an_answer_too() {
    let computer = Computer::ready();
    let mut paused = computer.until("start.pending", &["up", "--type", "t3.small", "--json"]);
    signal(&paused, Signal::TERM);
    // It says nothing until its answer, so its second signal is what shows that both arrived.
    signal(&paused, Signal::INT);
    // A busy system can hand both over at once and Ctrl+C first. Then the other one asks for nothing more, and only one
    // more Ctrl+C is the second time.
    let (sent_at, mut one_more) = (Instant::now(), true);
    wait("its end", || {
        if one_more && sent_at.elapsed() > Duration::from_secs(2) {
            one_more = false;
            signal(&paused, Signal::INT);
        }
        paused.process.try_wait().expect("asked")
    });
    let (status, output) = paused.ends();
    assert_eq!(status.code(), stopped_code());
    assert_eq!(text(&output.stderr), "");
    let answer: Value = serde_json::from_slice(&output.stdout).expect("one answer");
    assert_eq!(answer["error"]["cause"], "stopped");
}

#[test]
pub(crate) fn an_end_and_an_extension_that_are_stopped_say_what_is_not_known() {
    for (step, words, says) in [
        (
            "extend.reserved",
            &["extend", "demo", "--for", "1h", "--yes"][..],
            "its old end or the new one",
        ),
        (
            "end.recorded",
            &["down", "demo", "--yes"],
            "may still cost money",
        ),
        (
            "end.asked",
            &["down", "demo", "--yes"],
            "may still cost money",
        ),
    ] {
        let computer = Computer::ready();
        let id = computer.up("demo", &[]);
        let paused = computer.until(step, words);
        signal(&paused, Signal::INT);
        let (status, output) = paused.ends();
        let said = text(&output.stderr);
        assert_eq!(status.code(), stopped_code(), "{step}: {said}");
        assert!(said.contains(says) && said.contains(&id), "{step}: {said}");
        // A service beside it may have finished the end by now.
        if computer.tether.is_none() {
            assert_eq!(computer.result(&["ps"])["open_servers"], 1, "{step}");
        }
        computer.result(&["down", &id]);
        assert_eq!(computer.cloud().left(), [], "{step}");
    }
}
