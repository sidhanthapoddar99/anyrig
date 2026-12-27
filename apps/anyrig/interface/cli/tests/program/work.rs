//! `anyrig exec` as a script uses it, on a server that is this computer, through the system's own `ssh` and
//! `sshd`.

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Output, Stdio},
};

use anyrig_types::cause::Cause;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::computer::{Computer, Paused, text, wait, write_config};

fn with_server() -> (Computer, String) {
    let computer = Computer::ready();
    let id = computer.up("demo", &["--yes"]);
    (computer, id)
}

fn exec(computer: &Computer, words: &[&str]) -> Output {
    computer.run(&[&["exec", "demo", "--"], words].concat())
}

/// The one answer of a run with `--json`, and the program's exit code.
pub(crate) fn answer(output: &Output) -> (Option<i32>, Value) {
    assert_eq!(
        text(&output.stderr),
        "",
        "it says nothing beside its answer"
    );
    let answer = serde_json::from_slice(&output.stdout).expect("one JSON answer");
    (output.status.code(), answer)
}

fn the_runs(computer: &Computer) -> Vec<Value> {
    let past = computer.result(&["history"]);
    past["runs"].as_array().expect("a list").clone()
}

#[test]
fn a_command_speaks_for_itself_and_its_code_is_the_programs() {
    let (computer, id) = with_server();
    for code in [0, 1, 2, 7, 42, 255] {
        let script = format!("printf 'a\\nb'; echo oh >&2; exit {code}");
        let output = exec(&computer, &["sh", "-c", &script]);
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(output.stdout, b"a\nb");
        assert_eq!(output.stderr, b"oh\n");
        answers_in_json(&computer, &id, code, &script);
    }
    let killed = exec(&computer, &["sh", "-c", "kill -KILL $$"]);
    assert_eq!(killed.status.code(), Some(137));
}

/// The same command with `--json`: one answer at the end, and what it printed is in the files.
fn answers_in_json(computer: &Computer, id: &str, code: i32, script: &str) {
    let output = computer.run(&["--json", "exec", id, "--", "sh", "-c", script]);
    let (got, answer) = answer(&output);
    assert_eq!(got, Some(code));
    assert_eq!(answer["ok"], true, "it ran to its end, whatever its code");
    let result = &answer["result"];
    for (key, value) in [
        ("exit_code", json!(code)),
        ("server", json!(id)),
        ("server_name", json!("demo")),
        ("command", json!(["sh", "-c", script])),
        ("folder", Value::Null),
        ("is_whole", json!(true)),
        ("server_ends_at", json!("2026-01-01T04:00:00Z")),
    ] {
        assert_eq!(result[key], value, "{key}");
    }
    let kept = |which: &str| fs::read(result[which].as_str().expect("a path")).expect("kept");
    assert_eq!(kept("stdout"), b"a\nb");
    assert_eq!(kept("stderr"), b"oh\n");
}

/// Nearly every program ends with 1 or 2 sometimes, so neither may mean that anyrig itself failed.
#[test]
fn a_mistake_of_anyrig_has_none_of_the_commands_usual_codes() {
    let (computer, _) = with_server();
    for words in [
        &["exec", "demo"][..],
        &["exec", "demo", "uname"],
        &["exec", "demo", "--nothing", "--", "uname"],
        &["exec", "demo", "--", "--cwd", "/tmp"],
    ] {
        let output = computer.run(words);
        assert_eq!(output.status.code(), Some(125), "{words:?}");
        assert_eq!(text(&output.stdout), "");
        let output = computer.run(&[&["--json"], words].concat());
        let (code, answer) = answer(&output);
        assert_eq!(code, Some(125), "{words:?}");
        assert_eq!(answer["error"]["cause"], "usage");
    }
    for (words, cause) in [
        (&["exec", "nobody", "--", "true"][..], Cause::NotFound),
        (
            &["exec", "demo", "--cwd", "/no/where", "--", "true"],
            Cause::NoFolder,
        ),
    ] {
        let output = computer.run(words);
        assert_eq!(output.status.code(), Some(cause.exit_code().into()));
    }
    assert_eq!(the_runs(&computer), Vec::<Value>::new());
}

#[test]
fn what_stands_behind_the_dashes_is_for_the_command() {
    let (computer, _) = with_server();
    let words = [
        "printf",
        "%s|",
        "--json",
        "--version",
        "--",
        "a  b",
        "$HOME",
    ];
    let output = exec(&computer, &words);
    assert_eq!(text(&output.stdout), "--json|--version|--|a  b|$HOME|");
}

#[test]
fn what_is_piped_in_goes_to_the_command() {
    let (computer, _) = with_server();
    // Every byte, and more than any buffer on the way holds.
    let all: Vec<u8> = (0..5_000_000_u32)
        .map(|at| (at.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let mut process = computer
        .command(&["exec", "demo", "--", "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("it starts");
    let mut to = process.stdin.take().expect("piped");
    let mut from = process.stdout.take().expect("piped");
    let sent = all.clone();
    let sends = std::thread::spawn(move || to.write_all(&sent));
    let mut got = Vec::new();
    from.read_to_end(&mut got).expect("read");
    sends.join().expect("no panic").expect("sent");
    assert!(process.wait().expect("ended").success());
    assert!(got == all, "{} of {} bytes", got.len(), all.len());
}

#[test]
fn history_shows_what_ran_with_its_code_and_where_its_output_is() {
    let (computer, id) = with_server();
    let code = exec(&computer, &["sh", "-c", "echo hello; exit 3"]);
    assert_eq!(code.status.code(), Some(3));
    let [run] = &the_runs(&computer)[..] else {
        panic!("one run");
    };
    assert_eq!((&run["server"], &run["exit_code"]), (&json!(id), &json!(3)));
    let kept = run["stdout"].as_str().expect("a path");
    assert_eq!(fs::read_to_string(kept).expect("kept"), "hello\n");
    let listed = computer.run(&["history"]);
    let folder = Path::new(kept).parent().expect("a folder");
    let listed = text(&listed.stdout);
    let mut lines = listed.lines();
    assert!(
        lines.any(|line| line.contains("echo hello; exit 3")
            && line.contains(folder.to_str().expect("text")))
    );

    // The record of the run outlives its server, and so does what it printed.
    computer.result(&["down", "demo"]);
    assert_eq!(the_runs(&computer)[0]["stdout"], json!(kept));
    let refused = exec(&computer, &["true"]);
    assert_eq!(
        refused.status.code(),
        Some(Cause::NotFound.exit_code().into())
    );
}

fn signal(process: &std::process::Child, signal: Signal) {
    kill_process(Pid::from_child(process), signal).expect("told");
}

/// A command that is at work on the server and has said so.
fn at_work(computer: &Computer, script: &str) -> std::process::Child {
    let words = ["exec", "demo", "--", "sh", "-c", script];
    let mut process = computer
        .command_told("--default-signal=INT,HUP", &words)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    let mut up = [0; 3];
    let out = process.stdout.as_mut().expect("piped");
    out.read_exact(&mut up).expect("it is up");
    process
}

/// Whether a program with these words runs on this computer, which is the server.
fn runs(words: &str) -> bool {
    let found = Command::new("pgrep").args(["-f", "-x", words]).output();
    found.expect("pgrep starts").status.success()
}

#[test]
fn ctrl_c_ends_the_command_on_the_server() {
    let (computer, _) = with_server();
    for (one, told) in [(Signal::INT, 1), (Signal::TERM, 2)] {
        // The same test may run in another checkout, and its programs would be found too.
        let sleep = format!("sleep 100.{}{told}", std::process::id());
        let mut process = at_work(&computer, &format!("echo up; {sleep}; true"));
        wait("the command", || runs(&sleep).then_some(()));
        signal(&process, one);
        let mut said = String::new();
        let mut err = process.stderr.take().expect("piped");
        err.read_to_string(&mut said).expect("read");
        let code = process.wait().expect("ended").code();
        assert_eq!(code, Some(Cause::Stopped.exit_code().into()), "{said}");
        // A server that is a Mac cannot say that nothing is left.
        let says = if cfg!(target_os = "linux") {
            "with everything it had started"
        } else {
            "its group of processes has ended"
        };
        assert!(said.contains(says), "{said}");
        assert!(!runs(&sleep));
    }
}

#[test]
pub(crate) fn a_run_whose_anyrig_was_killed_is_closed_by_the_next_one() {
    for step in ["run.recorded", "run.started", "run.ended"] {
        let (computer, _) = with_server();
        let paused: Paused = computer.until(step, &["exec", "demo", "--", "echo", "hello"]);
        assert_eq!(the_runs(&computer)[0]["ended_at"], Value::Null, "{step}");
        // One that is at work is left alone.
        assert!(exec(&computer, &["true"]).status.success());
        let first = |computer: &Computer| {
            let mut all = the_runs(computer).into_iter();
            all.find(|run| run["name"] == "echo hello").expect("listed")
        };
        assert_eq!(first(&computer)["ended_at"], Value::Null, "{step}");
        drop(paused);
        assert!(exec(&computer, &["true"]).status.success());
        let run = first(&computer);
        assert_ne!(run["ended_at"], Value::Null, "{step}");
        assert_eq!(run["exit_code"], Value::Null, "nobody saw how it ended");
        let locks = fs::read_dir(computer.home().join("locks")).expect("a folder");
        let left = locks.filter(|one| {
            let name = one.as_ref().expect("read").file_name();
            name.to_string_lossy()
                .contains(run["id"].as_str().expect("an ID"))
        });
        assert_eq!(left.count(), 0, "{step}");
    }
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux can end what still runs on the played server"
)]
fn the_end_of_a_server_ends_what_runs_there() {
    let (computer, _) = with_server();
    let mut process = at_work(&computer, "echo up; sleep 100");
    computer.result(&["down", "demo"]);
    let run = the_runs(&computer).remove(0);
    assert_ne!(run["ended_at"], Value::Null);
    let code = wait("its end", || process.try_wait().expect("asked")).code();
    assert_eq!(code, Some(Cause::ConnectionLost.exit_code().into()));
    assert_eq!(the_runs(&computer).remove(0)["exit_code"], Value::Null);

    // Also when no anyrig is there any more to see it break.
    let (computer, _) = with_server();
    drop(computer.until("run.started", &["exec", "demo", "--", "sleep", "100"]));
    assert_eq!(the_runs(&computer)[0]["ended_at"], Value::Null);
    computer.result(&["down", "demo"]);
    assert_ne!(the_runs(&computer)[0]["ended_at"], Value::Null);
}

#[test]
fn many_programs_share_one_connection() {
    let (computer, _) = with_server();
    // The start made one for each of the server's two host keys, and the second one is still open.
    let doors = computer.doors.as_ref().expect("doors");
    let before = doors.taken();
    let all: Vec<_> = (0..6)
        .map(|which| {
            let mut command = computer.command(&["exec", "demo", "--", "echo", &which.to_string()]);
            let process = command.stdout(Stdio::piped()).spawn();
            (which, process.expect("it starts"))
        })
        .collect();
    for (which, process) in all {
        let output = process.wait_with_output().expect("it ended");
        assert_eq!(text(&output.stdout), format!("{which}\n"));
    }
    assert_eq!((before, doors.taken()), (2, 2));
}

#[test]
fn a_plan_says_that_a_name_is_taken() {
    let (computer, id) = with_server();
    let words = ["up", "--type", "t3.small", "--name", "demo", "--dry-run"];
    assert_eq!(computer.result(&words)["same_name"], json!([id]));
    let said = computer.run(&words);
    let said = text(&said.stdout);
    assert!(
        said.contains("an open server has this name already") && said.contains(&id),
        "{said}"
    );
    let other = ["up", "--type", "t3.small", "--name", "other", "--dry-run"];
    assert_eq!(computer.result(&other)["same_name"], json!([]));
    assert!(!text(&computer.run(&other).stdout).contains("Same name"));

    // With two of them only an ID says which one is meant.
    let second = computer.up("demo", &["--yes"]);
    let refused = exec(&computer, &["true"]);
    assert_eq!(refused.status.code(), Some(125));
    assert!(text(&refused.stderr).contains(&second));
    assert!(
        computer
            .run(&["exec", &second, "--", "true"])
            .status
            .success()
    );
}

#[test]
fn a_broken_config_keeps_nobody_away_from_a_server() {
    let (computer, _) = with_server();
    write_config(&computer, "[caps]\nday = nonsense\n");
    assert!(exec(&computer, &["true"]).status.success());
}

/// `anyrig exec demo -- yes | head -1`
#[test]
fn a_reader_that_has_enough_ends_the_command() {
    let (computer, _) = with_server();
    let mut process = computer
        .command(&["exec", "demo", "--", "yes"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("it starts");
    let mut some = [0; 2];
    let mut out = process.stdout.take().expect("piped");
    out.read_exact(&mut some).expect("read");
    drop(out);
    let status = wait("its end", || process.try_wait().expect("asked"));
    assert_eq!(status.code(), Some(141));
}

/// Longer than one word and with signs of a shell, so that a part of it left anywhere is found.
const SECRET: &str = "nobody's may/read \"$this\"";

/// The command gets it as it was typed, and nothing that is written down or shown has it.
#[test]
fn a_secret_in_a_command_reaches_the_server_and_is_kept_nowhere() {
    let (computer, _) = with_server();
    let got = computer.dir.path().join("got");
    let writes = format!("printf %s \"$2\" >'{}'", got.display());
    let words = ["sh", "-c", &writes, "it", "--password", SECRET, "last"];
    let output =
        computer.run(&[&["--json", "exec", "demo", "--sample", "--"], &words[..]].concat());
    let (code, answer) = answer(&output);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(fs::read_to_string(&got).expect("it ran"), SECRET);
    let shown = json!(["sh", "-c", &writes, "it", "--password", "[secret]", "last"]);
    assert_eq!(answer["result"]["command"], shown);
    assert_eq!(the_runs(&computer)[0]["command"], shown);

    // The shell of the person has put the value there already.
    let words = ["exec", "demo", "--", "sh", "-c", &writes, "it", "x", SECRET];
    let output = computer.command(&words).env("DB_PASSWORD", SECRET).output();
    assert!(output.expect("it starts").status.success());
    assert_eq!(fs::read_to_string(&got).expect("it ran"), SECRET);
    for words in [
        &["history"][..],
        &["history", "--json"],
        &["ps"],
        &["cost", "--rows", "runs", "--csv"],
    ] {
        let said = computer.run(words);
        assert!(
            !text(&said.stdout).contains("may/read"),
            "{words:?}: {said:?}"
        );
    }
    assert_eq!(
        computer.files_with("may/read"),
        Vec::<std::path::PathBuf>::new()
    );
}
