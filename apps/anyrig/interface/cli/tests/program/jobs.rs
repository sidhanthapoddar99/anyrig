//! `anyrig run`: a server of its own for one command, which is gone after it whatever happens.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, Paused, text},
    stopped::{signal, stopped_code},
};

const JOB: [&str; 6] = ["run", "--type", "t3.small", "--name", "demo", "--yes"];
/// The points in the middle of each of the five steps, and one behind it.
pub(crate) const STEPS: [&str; 10] = [
    "start.pending",
    "job.started",
    "push.sending",
    "job.pushed",
    "run.started",
    "job.ran",
    "pull.recorded",
    "job.pulled",
    "end.recorded",
    "end.gone",
];

/// The words of a job that pushes the folder `src`, runs this and pulls `out`.
pub(crate) fn job(script: &str) -> Vec<&str> {
    let rest = ["--push", "src", "--pull", "out", "--", "sh", "-c", script];
    [&JOB[..], &rest].concat()
}

/// A computer with a file to push.
pub(crate) fn computer() -> Computer {
    let computer = Computer::ready();
    fs::create_dir(computer.work().join("src")).expect("made");
    fs::write(computer.work().join("src/in"), "it").expect("written");
    computer
}

fn code(cause: Cause) -> Option<i32> {
    Some(i32::from(cause.exit_code()))
}

/// Nothing runs at the provider, nothing is open here, and the next start finds nothing to settle.
#[track_caller]
fn is_over(computer: &Computer) {
    assert_eq!(computer.cloud().left(), []);
    assert_eq!(computer.result(&["ps"])["servers"], json!([]));
    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["settled"], json!([]));
    let locks = fs::read_dir(computer.home().join("locks")).expect("read");
    let locks = locks.map(|one| one.expect("a file").file_name().into_string());
    let ours = started["id"].as_str().expect("an ID");
    let left: Vec<_> = locks
        .map(|name| name.expect("text"))
        .filter(|name| name.starts_with("rec_") && !name.contains(ours))
        .collect();
    let servers = computer.cloud().starts();
    // Those of the servers stay. The one of the job goes with it.
    assert!(left.len() < servers, "{left:?} of {servers}");
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|why| panic!("{}: {why}", path.display()))
}

#[test]
pub(crate) fn it_pushes_runs_pulls_and_ends_and_gives_the_commands_own_code() {
    let computer = computer();
    for (number, exit) in [0, 1, 2, 42, 125].into_iter().enumerate() {
        let into = format!("results-{number}");
        fs::create_dir(computer.work().join(&into)).expect("made");
        let script = format!("mkdir out; cat in >out/it; echo said; echo err >&2; exit {exit}");
        let words = [
            &JOB[..],
            &["--push", "src", "--pull", "out", "--into", &into],
            &["--", "sh", "-c", &script],
        ];
        let output = computer.run(&words.concat());
        let err = text(&output.stderr);
        assert_eq!(output.status.code(), Some(exit), "{err}");
        assert_eq!(text(&output.stdout), "said\n", "and nothing of anyrig");
        assert!(err.contains("err\n"), "{err}");
        assert_eq!(read(&computer.work().join(into).join("out/it")), "it");
        assert_eq!(computer.cloud().left(), []);
    }
    is_over(&computer);
}

#[test]
fn a_program_gets_each_step_as_its_own_command_answers_it() {
    let computer = computer();
    let script = "echo said; mkdir out; echo x >out/y; exit 3";
    let (exit, answer) = computer.json_of(&job(script));
    assert_eq!(exit, 3);
    assert_eq!(answer["ok"], true, "the command ran to its end");
    let result = &answer["result"];
    assert_eq!(result["server"]["outcome"], "started");
    assert_eq!(result["pushed"]["files"], 1);
    assert_eq!(result["ran"]["exit_code"], 3);
    let printed = result["ran"]["stdout"].as_str().expect("a path");
    assert_eq!(read(Path::new(printed)), "said\n");
    assert_eq!(result["pulled"][0]["files"], 1);
    assert_eq!(result["not_there"], json!([]));
    assert_eq!(result["runs_until"], Value::Null);
    // An hour is the least that a server costs.
    assert_eq!(result["cost"], 360_000);
    is_over(&computer);
}

/// Everything that is wrong on this computer is said before a server costs anything.
#[test]
fn what_cannot_go_well_starts_nothing() {
    let computer = computer();
    fs::write(computer.work().join("taken"), "").expect("written");
    fs::write(computer.work().join(".env"), "").expect("written");
    let wrong: [&[&str]; 8] = [
        &["--pull", "taken", "--", "true"],
        &["--pull", "a/out", "--pull", "b/out", "--", "true"],
        &["--pull", "out", "--into", "nowhere", "--", "true"],
        &["--into", ".", "--", "true"],
        &["--push", ".env", "--", "true"],
        &["--push", "nowhere", "--", "true"],
        &["--key", "one", "--", "true"],
        &[],
    ];
    for words in wrong {
        let words = [&JOB[..], words].concat();
        let (exit, answer) = computer.json_of(&words);
        assert_eq!(answer["ok"], false, "{words:?}: {answer}");
        let cause = answer["error"]["cause"].as_str().expect("a cause");
        let is_ours = exit == 125 || exit == i32::from(Cause::InTheWay.exit_code());
        assert!(
            is_ours && ["usage", "in-the-way"].contains(&cause),
            "{answer}"
        );
    }
    let dry = &JOB[..JOB.len() - 1];
    let dry = [dry, &["--dry-run", "--push", "src", "--", "true"]].concat();
    let plan = computer.result_of(&dry);
    assert_eq!(plan["server"]["outcome"], "planned");
    assert_eq!(plan["ran"], Value::Null);
    let said = computer.run(&dry);
    assert!(text(&said.stdout).contains("Then the server is ended"));
    assert_eq!(computer.cloud().starts(), 0);

    // A program needs leave, for a job as for any other start.
    fs::remove_file(computer.work().join("anyrig.toml")).expect("removed");
    let (exit, _) = computer.json_of(&job("true"));
    assert_eq!(Some(exit), code(Cause::NotOptedIn));
    assert_eq!(computer.cloud().starts(), 0);
}

#[test]
pub(crate) fn ctrl_c_at_any_step_ends_the_server() {
    for step in STEPS {
        for by in [Signal::INT, Signal::HUP] {
            let computer = computer();
            let mut paused = computer.until(step, &job("mkdir out; echo x >out/y"));
            signal(&paused, by);
            hears_it_stop(&mut paused);
            let output = paused.finish();
            let said = text(&output.stderr);
            // Once everything has come back there is nothing left to stop.
            let is_done = ["job.pulled", "end.recorded", "end.gone"].contains(&step);
            let expected = if is_done { Some(0) } else { stopped_code() };
            assert_eq!(output.status.code(), expected, "{step}: {said}");
            assert_eq!(computer.work().join("out").exists(), is_done, "{step}");
            is_over(&computer);
        }
    }
}

fn hears_it_stop(paused: &mut Paused) {
    let mut lines = BufReader::new(paused.process.stderr.as_mut().expect("piped")).lines();
    let found = lines.any(|line| line.expect("text").contains("The server is ended"));
    assert!(found, "it never said that it stops");
}

/// The system says that a terminal closed, and so does the shell in it. That is no second Ctrl+C, which
/// would leave the server behind.
/// Only Linux can find what still runs on the played server then, and end it.
#[cfg(target_os = "linux")]
#[test]
fn a_terminal_that_closes_twice_still_ends_the_server() {
    let computer = computer();
    let mut paused = computer.until("run.started", &job("sleep 100"));
    signal(&paused, Signal::HUP);
    hears_it_stop(&mut paused);
    signal(&paused, Signal::HUP);
    signal(&paused, Signal::TERM);
    let output = paused.finish();
    assert_eq!(output.status.code(), stopped_code());
    is_over(&computer);
}

/// Only Linux can find what still runs on the played server then, and end it.
#[cfg(target_os = "linux")]
#[test]
fn a_second_ctrl_c_stops_at_once_and_the_next_start_ends_the_server() {
    let computer = computer();
    let mut paused = computer.until("run.started", &job("sleep 100"));
    signal(&paused, Signal::INT);
    hears_it_stop(&mut paused);
    signal(&paused, Signal::INT);
    let (status, output) = paused.ends();
    assert_eq!(status.code(), stopped_code());
    let id = computer.result(&["ps"])["servers"][0]["id"].clone();
    let says = format!("server {} may still run", id.as_str().expect("an ID"));
    let said = text(&output.stderr);
    assert!(said.contains(&says), "{said}");
    let started = computer.result(&["up", "--type", "t3.small"]);
    let settled = json!([{"id": id, "outcome": "ended", "problem": null, "kept": null}]);
    assert_eq!(started["settled"], settled);
    assert_eq!(computer.cloud().left().len(), 1);
}

/// Killed at any step, its server ends with the next start. Without one it ends by itself.
#[test]
fn a_job_that_is_killed_at_any_step_leaves_no_server_up() {
    for step in STEPS {
        for is_alone in [false, true] {
            let computer = computer();
            let words = job("mkdir out; echo x >out/y");
            // Dropping it kills it.
            drop(computer.until(step, &words));
            let id = computer.result(&["ps"])["servers"][0]["id"].clone();
            assert!(id.is_string(), "{step}: it is still on record");
            if is_alone {
                computer.cloud().pass_time(SignedDuration::from_hours(9));
                assert_eq!(computer.cloud().left(), [], "{step}");
                continue;
            }
            let started = computer.result(&["up", "--type", "t3.small"]);
            assert_eq!(started["settled"][0]["id"], id, "{step}");
            assert_eq!(started["settled"][0]["problem"], Value::Null, "{step}");
            assert_eq!(computer.cloud().left().len(), 1, "{step}");
        }
    }
}

/// The lock of a job is what tells the two apart.
#[test]
fn a_job_at_work_keeps_its_server_while_others_start() {
    let computer = computer();
    let paused = computer.until("run.started", &job("mkdir out; echo x >out/y"));
    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["settled"], json!([]));
    assert_eq!(computer.cloud().left().len(), 2);
    let output = paused.finish();
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(computer.cloud().left().len(), 1);
}

#[test]
fn a_kept_server_stays_and_says_until_when() {
    let computer = computer();
    let words = [&JOB[..], &["--keep", "--", "sh", "-c", "exit 4"]].concat();
    let output = computer.run(&words);
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(4), "{said}");
    assert!(said.contains("demo ends by itself"), "{said}");
    assert!(said.contains("End it sooner: anyrig down"), "{said}");
    // It belongs to no job, so no start ends it, also when the job had been killed.
    drop(computer.until("run.started", &words));
    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["settled"], json!([]));
    assert_eq!(computer.cloud().left().len(), 3);
    computer.cloud().pass_time(SignedDuration::from_hours(9));
    assert_eq!(computer.cloud().left(), []);
}

/// What was paid for is not thrown away: the server stays until its own end, and the money for that is set
/// aside already.
#[test]
pub(crate) fn results_that_cannot_come_back_keep_the_server_up() {
    let computer = computer();
    // The command itself puts something in the way here, while the job is at work.
    let there = computer.work().join("out");
    let script = format!("mkdir out; echo x >out/y; echo z >'{}'", there.display());
    let output = computer.run(&job(&script));
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::InTheWay), "{said}");
    assert!(said.contains("The command ended with code 0"), "{said}");
    assert!(said.contains("out did not come back"), "{said}");
    assert!(said.contains("demo ends by itself"), "{said}");
    let id = computer.result(&["ps"])["servers"][0]["id"].clone();
    let id = id.as_str().expect("an ID");
    assert!(said.contains(&format!("anyrig pull {id} out")), "{said}");
    assert!(said.contains(&format!("anyrig down {id}")), "{said}");
    // No later start takes them away, and they do come back.
    let started = computer.result(&["up", "--type", "t3.small", "--name", "other"]);
    assert_eq!(started["settled"], json!([]));
    computer.result(&["pull", id, "out", "again"]);
    assert_eq!(read(&computer.work().join("again/y")), "x\n");
    computer.result(&["down", id]);
}

/// A path that is not there is a surprise only after a command that went well.
#[test]
fn what_a_failed_command_had_not_made_keeps_nothing_up() {
    let computer = computer();
    let output = computer.run(&job("exit 7"));
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(7), "{said}");
    assert!(said.contains("out was not there"), "{said}");
    assert_eq!(computer.cloud().left(), []);

    let output = computer.run(&job("mkdir otu"));
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::NoFolder), "{said}");
    assert!(said.contains("Look where it is: anyrig exec"), "{said}");
    assert_eq!(computer.cloud().left().len(), 1);
}

#[test]
fn a_push_that_fails_runs_nothing_and_ends_the_server() {
    let computer = computer();
    let paused = computer.until("job.started", &job("echo ran"));
    fs::remove_dir_all(computer.work().join("src")).expect("removed");
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::CopyBroken), "{said}");
    assert!(said.contains("demo is gone"), "{said}");
    assert_eq!(text(&output.stdout), "", "nothing ran");
    is_over(&computer);
}

/// Nobody knows how the command went, and the server is ended all the same.
/// Only Linux can find what still runs on the played server then, and end it.
#[cfg(target_os = "linux")]
#[test]
fn a_connection_that_breaks_ends_the_server_too() {
    let computer = computer();
    let words = [&JOB[..], &["--", "sleep", "100"]].concat();
    let paused = computer.until("run.started", &words);
    computer.doors.as_ref().expect("doors").cut();
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::ConnectionLost), "{said}");
    assert!(said.contains("demo is gone"), "{said}");
    assert!(!said.contains("may still run there"), "{said}");
    is_over(&computer);
}

/// An end that nobody confirms is worth more than the code of the command.
#[test]
fn an_end_that_fails_is_said_and_tried_again_by_the_next_start() {
    let computer = computer();
    let paused = computer.until("job.pulled", &job("mkdir out"));
    for _ in 0..3 {
        computer
            .cloud()
            .make_trouble(Operation::End, Trouble::NotAllowed);
    }
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::NotAllowed), "{said}");
    assert!(said.contains("The command ended with code 0"), "{said}");
    assert!(said.contains("demo is not confirmed as gone"), "{said}");
    assert_eq!(computer.cloud().left().len(), 1);
    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["settled"][0]["outcome"], "ended");
    assert_eq!(computer.cloud().left().len(), 1);
}

/// Somebody ends the server while its command runs.
/// Only Linux can find what still runs on the played server then, and end it.
#[cfg(target_os = "linux")]
#[test]
fn a_server_that_is_ended_by_hand_ends_its_job() {
    let computer = computer();
    let words = [&JOB[..], &["--", "sleep", "100"]].concat();
    let paused = computer.until("run.started", &words);
    computer.result(&["down", "demo"]);
    let output = paused.finish();
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), code(Cause::ConnectionLost), "{said}");
    is_over(&computer);
}

/// Nobody knows then what still costs money, so the job does not begin, and nothing of it stays here.
#[test]
fn while_the_provider_gives_no_answer_no_job_begins() {
    let computer = computer();
    computer.up("other", &[]);
    let cloud = computer.cloud();
    let quiet = cloud.left()[0].id.clone();
    cloud.keep_quiet_about(&quiet, true);
    let files = || {
        fs::read_dir(computer.home().join("locks"))
            .expect("read")
            .count()
    };
    let before = files();
    for _ in 0..2 {
        let output = computer.run(&job("mkdir out"));
        let said = text(&output.stderr);
        assert_eq!(output.status.code(), code(Cause::Unreachable), "{said}");
        assert!(said.contains("so nothing was changed"), "{said}");
    }
    assert_eq!(cloud.starts(), 1);
    assert_eq!(files(), before, "a job that never began leaves no lock");
    cloud.keep_quiet_about(&quiet, false);
    let output = computer.run(&job("mkdir out"));
    assert!(output.status.success(), "{}", text(&output.stderr));
}
