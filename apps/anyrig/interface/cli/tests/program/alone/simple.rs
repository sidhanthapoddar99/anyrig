//! A job on one server, from its start until its code and its files are here.

use std::fs;

use anyrig_types::cause::Cause;
use serde_json::json;

use super::{Alone, START};
use crate::computer::text;

fn code(cause: Cause) -> i32 {
    i32::from(cause.exit_code())
}

#[test]
fn it_goes_on_alone_and_gives_its_own_code_and_its_files() {
    let alone = Alone::new();
    let id = alone.start(&["--end", "--pull", "work"]);
    // The program that started it is long over.
    let open = alone.computer.result(&["jobs"]);
    assert_eq!(open["jobs"][0]["state"], "running", "{open}");
    assert_eq!(open["jobs"][0]["last_line"], "began at 0");
    assert_eq!(alone.output(&id), "began at 0\n");
    assert_eq!(alone.servers().len(), 1);

    alone.lets_it_end();
    let (code, ended) = alone.waits(&id);
    assert_eq!(code, 3, "{ended}");
    assert_eq!(ended["ok"], true, "the command ran to its end");
    assert_eq!(ended["result"]["job"]["state"], "ended");
    let work = alone.computer.work().join("work");
    assert_eq!(fs::read_to_string(work).expect("it came"), "1\n");
    assert_eq!(alone.output(&id), "began at 0\n");
    assert_eq!(alone.began().len(), 1);
    alone.is_over();
    // It is over for everybody who asks later, with the same code.
    assert_eq!(alone.waits(&id).0, 3);
    assert_eq!(alone.computer.result(&["jobs"])["jobs"], json!([]));
}

/// Without `--end` the server is the person's, as after `anyrig up`.
#[test]
fn its_server_stays_until_its_own_end_when_nobody_asked_for_another() {
    let alone = Alone::new();
    let id = alone.start(&[]);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    let servers = alone.computer.result(&["ps"]);
    let servers = servers["servers"].as_array().expect("a list");
    assert_eq!(servers.len(), 1);
    assert_eq!(alone.servers().len(), 1);
    alone.computer.result(&["down", "demo"]);
    alone.is_over();
}

#[test]
fn exec_leaves_one_on_a_server_that_runs_already() {
    let alone = Alone::new();
    alone.computer.up("mine", &[]);
    let script = alone.script();
    let words = [
        "exec",
        "mine",
        "--background",
        "--json",
        "--",
        "sh",
        "-c",
        &script,
    ];
    let left = alone.computer.result_of(&words);
    assert_eq!(left["server"], json!(null), "it was there before");
    alone.begins();
    let id = left["job"]["job"]["id"].as_str().expect("an ID").to_owned();
    // The old word for the same command.
    assert_eq!(
        alone.computer.result(&["job", "show", &id])["job"]["id"],
        json!(id)
    );
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    assert_eq!(alone.servers().len(), 1, "it was never the job's own");
}

#[test]
fn a_stop_ends_all_of_it_and_says_so() {
    let alone = Alone::new();
    let id = alone.start(&["--end"]);
    let stopped = alone.computer.result(&["jobs", "stop", &id]);
    assert_eq!(stopped["job"]["state"], "stopped", "{stopped}");
    let (code_of_wait, answer) = alone.waits(&id);
    assert_eq!(code_of_wait, code(Cause::Stopped), "{answer}");
    alone.is_over();
    assert_eq!(alone.began().len(), 1);
}

/// Its server went and nobody allowed another one. What it did until then is not known, so there is no code of it.
#[test]
fn one_whose_server_is_taken_back_is_lost_and_never_a_success() {
    let alone = Alone::new();
    let id = alone.start(&["--capacity", "spot"]);
    alone.show(&id);
    alone.takes_back();
    let (lost, answer) = alone.waits(&id);
    assert_eq!(lost, 58, "{answer}");
    assert_eq!(lost, code(Cause::JobLost));
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(
        message.contains("the provider took its server back"),
        "{message}"
    );
    alone.is_over();
    assert_eq!(alone.computer.cloud().starts(), 1);
    // What came here before is still here.
    assert_eq!(alone.output(&id), "began at 0\n");
}

#[test]
fn a_dry_run_shows_the_price_and_all_that_follows_and_starts_nothing() {
    let alone = Alone::new();
    let words = [
        &START[..6],
        &["--capacity", "spot", "--max-usd", "4", "--within", "12h"],
        &["--save", "work", "--dry-run", "--", "train"],
    ];
    let said = alone.computer.run(&words.concat());
    let said = text(&said.stdout);
    for part in [
        "The job runs",
        "Saves",
        "work every 10m to this computer, while it is on",
        "The command then runs again, from its last save",
        "no more than $4.00 together and no longer than 12h 00m",
        "nobody sees whether the job still runs",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert_eq!(alone.computer.cloud().starts(), 0);
}

/// Someone who looks at the list of processes here, or reads the log of the service, sees no word of the command. A
/// secret may stand there.
#[test]
#[cfg(target_os = "linux")]
fn the_words_of_a_command_stand_in_no_process_and_no_log() {
    let alone = Alone::new();
    let script = format!(": HushToken; {}", alone.script());
    let words = Alone::words(&["--end"], &script);
    let paused = alone.computer.until("job.asked", &words);
    let ours = alone.computer.program.to_str().expect("text").to_owned();
    let mut seen = 0;
    for one in fs::read_dir("/proc").expect("read").flatten() {
        let line = fs::read(one.path().join("cmdline")).unwrap_or_default();
        let line = String::from_utf8_lossy(&line).into_owned();
        let environ = fs::read(one.path().join("environ")).unwrap_or_default();
        let folder = alone.computer.dir.path().to_str().expect("text");
        if String::from_utf8_lossy(&environ).contains(folder) || line.contains(folder) {
            seen += 1;
            assert!(
                !line.contains("HushToken") || line.starts_with(&ours),
                "{line}"
            );
        }
    }
    assert!(seen > 2, "the program, its ssh and the server's");
    paused.finish();
    alone.begins();
    let id = alone.only();
    alone.ends_with(0);
    assert_eq!(alone.waits(&id).0, 0);
    for one in fs::read_dir(alone.computer.home()).expect("read").flatten() {
        let name = one.file_name();
        let holds = fs::read(one.path())
            .is_ok_and(|text| String::from_utf8_lossy(&text).contains("HushToken"));
        let is_database = name.to_string_lossy().starts_with("anyrig.db");
        assert!(!holds || is_database, "{name:?}");
    }
}

/// The words are shown as they were typed, without what a terminal would do because of them.
#[test]
fn a_hostile_command_moves_no_cursor_and_forges_no_line() {
    let alone = Alone::new();
    let script = "printf 'one\\033[2Jtwo\\n'; : '\u{1b}[31m\nState  ended'; exit 0";
    let started = alone.computer.result_of(&Alone::words(&["--end"], script));
    let id = started["job"]["job"]["id"]
        .as_str()
        .expect("an ID")
        .to_owned();
    assert_eq!(alone.waits(&id).0, 0);
    for words in [
        &["jobs", "--all"][..],
        &["jobs", "show", &id],
        &["jobs", "saves", &id],
    ] {
        let said = alone.computer.run(words);
        let said = text(&said.stdout);
        assert!(!said.contains('\u{1b}'), "{said:?}");
        assert!(
            !said.lines().any(|line| line == "State  ended'; exit 0"),
            "{said}"
        );
    }
}
