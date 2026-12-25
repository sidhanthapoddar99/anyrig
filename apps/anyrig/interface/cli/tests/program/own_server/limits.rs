//! `--limit`, on an own server and on a rented one, and with samples.

use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use super::{Person, left};
use crate::computer::wait;

const TWO: &str = "setsid sleep 300 & sleep 300 & echo up; sleep 300";

#[test]
fn a_limit_ends_a_command_on_both_kinds_of_server() {
    let person = Person::with_a_server();
    person.up("demo", &[]);
    let from = Instant::now();
    let start = |name: &str, more: &[&str]| {
        let words = [
            &["exec", "--limit", "2s"],
            more,
            &[name, "--", "sh", "-c", TWO],
        ]
        .concat();
        let mut command = person.command(&words);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command.spawn().expect("it starts")
    };
    // At the same time, because each of them waits.
    let all = ["homelab", "demo"].map(|name| [start(name, &[]), start(name, &["--sample"])]);
    for program in all.into_iter().flatten() {
        let output = program.wait_with_output().expect("it ends");
        assert!(from.elapsed() >= Duration::from_millis(1500), "{output:?}");
        let code = i32::from(Cause::Stopped.exit_code());
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(said.contains("reached its limit of"), "{said}");
        // It has waited until the server said so, on a rented one as well.
        assert!(said.contains("the server ended it"), "{said}");
    }
    let past = person.result(&["history"]);
    let runs = past["runs"].as_array().expect("a list");
    assert_eq!(runs.len(), 4);
    for run in runs {
        assert_eq!(run["ended_by"], "limit", "{run}");
        assert_eq!(left(run["id"].as_str().expect("an ID")), 0);
    }
}

/// The program here is killed, and the limit counts on.
#[test]
fn a_limit_counts_on_without_the_program_here() {
    let person = Person::with_a_server();
    let words = ["exec", "homelab", "--limit", "2s", "--", "sh", "-c", TWO];
    let mut program = person.command(&words).spawn().expect("it starts");
    let id = wait("the run", || {
        let ps = person.result(&["ps"]);
        ps["own_runs"][0]["id"].as_str().map(str::to_owned)
    });
    super::kill(&mut program);
    wait("its end", || (left(&id) == 0).then_some(()));
    person.result(&["server", "check"]);
    let run = person.run_called(&id);
    assert_eq!(
        (&run["ended_by"], &run["cost"]),
        (&json!("not-seen"), &Value::Null),
        "{run}"
    );
    assert_eq!(person.lost(), [""; 0]);
}

#[test]
fn samples_are_kept_and_a_lost_run_says_that_nobody_saw_its_end() {
    let person = Person::with_a_server();
    let ran = person.result_of(&["exec", "--sample", "homelab", "--", "sleep", "3"]);
    assert!(ran["samples"].as_u64() > Some(0), "{ran}");
    let id = ran["id"].as_str().expect("an ID").to_owned();
    let samples = person.result(&["samples", &id]);
    assert_eq!(samples["may_still_run"], false, "{samples}");

    let words = ["exec", "--sample", "homelab", "--", "sleep", "300"];
    let mut program = person.command(&words).spawn().expect("it starts");
    let lost = wait("some samples", || {
        let ps = person.result(&["ps"]);
        let id = ps["own_runs"][0]["id"].as_str()?.to_owned();
        let samples = person.result(&["samples", &id]);
        let some = samples["samples"]
            .as_array()
            .is_some_and(|all| !all.is_empty());
        some.then_some(id)
    });
    super::kill(&mut program);
    // The next command that works there sees that nobody follows it.
    person.result(&["server", "check"]);
    let samples = person.result(&["samples", &lost]);
    assert_eq!(samples["may_still_run"], true, "{samples}");
    let text = person.run(&["samples", &lost]);
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    assert!(text.contains("may still run"), "{text}");
    person.result(&["stop", &lost]);
    wait("its end", || (left(&lost) == 0).then_some(()));
    wait("the end of the rest", || {
        person.servers.commands().is_empty().then_some(())
    });
}
