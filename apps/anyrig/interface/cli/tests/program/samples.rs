//! `--sample` and `anyrig samples`: what a server did while a command ran on it.

use anyrig_types::cause::Cause;
use serde_json::Value;

use crate::computer::{Computer, text};

/// A command that takes long enough for a few samples, and fails.
const COMMAND: [&str; 5] = ["--", "sh", "-c", "sleep 2.3; echo said; exit 3", "x"];

fn count(ran: &Value) -> u64 {
    ran["samples"].as_u64().expect("asked for")
}

/// How the table writes a value of the JSON answer.
fn in_a_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().expect("a number").to_string(),
        other => panic!("{other}"),
    }
}

#[test]
fn samples_of_a_command_are_kept_for_a_person_a_table_and_a_program() {
    let computer = Computer::ready();
    computer.up("demo", &[]);
    let words = [&["exec", "demo", "--sample"][..], &COMMAND].concat();
    let (exit, answer) = computer.json_of(&words);
    assert_eq!(exit, 3, "the command's own");
    let ran = &answer["result"];
    let id = ran["id"].as_str().expect("an ID");
    assert!(count(ran) >= 2, "{ran}");

    let all = computer.result(&["samples", id]);
    assert_eq!(
        (&all["run"], &all["server_name"]),
        (&ran["id"], &"demo".into())
    );
    let samples = all["samples"].as_array().expect("a list");
    assert_eq!(samples.len() as u64, count(ran));
    assert_eq!(all["step_seconds"], 1);
    let empty: u64 = all["gaps"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|gap| gap["seconds"].as_u64().expect("a number"))
        .sum();

    // The heads of the table are the names in the JSON answer, in their order.
    let csv = computer.run(&["samples", id, "--csv"]);
    let csv = text(&csv.stdout);
    let mut lines = csv.lines().map(|line| line.split(',').collect::<Vec<_>>());
    let head = lines.next().expect("a head");
    for (name, value) in samples[0].as_object().expect("a sample") {
        assert!(head.contains(&name.as_str()), "{name} is not in {head:?}");
        let first = csv.lines().nth(1).expect("a line").split(',');
        let cell = first
            .zip(&head)
            .find(|(_, its)| *its == name)
            .expect("a cell")
            .0;
        assert_eq!(cell, in_a_cell(value), "{name}");
    }
    assert_eq!(head.len(), samples[0].as_object().expect("a sample").len());
    let lines: Vec<_> = lines.collect();
    assert_eq!(lines.len() as u64, count(ran) + empty);
    assert!(lines.iter().all(|line| line.len() == head.len()));

    // Without an ID it is the last one.
    let shown = computer.run(&["samples"]);
    let shown = text(&shown.stdout);
    for part in [
        "demo",
        id,
        "one a second",
        "CPU",
        "Memory",
        "Received",
        "Highest",
    ] {
        assert!(shown.contains(part), "{part} is not in {shown}");
    }
    let runs = &computer.result(&["history"])["runs"];
    assert_eq!(runs[0]["is_sampled"], true);
}

#[test]
fn the_samples_of_a_job_outlive_its_server() {
    let computer = Computer::ready();
    let job = ["run", "--type", "t3.small", "--yes", "--sample"];
    let output = computer.run(&[&job[..], &COMMAND].concat());
    let err = text(&output.stderr);
    assert_eq!(
        (output.status.code(), text(&output.stdout)),
        (Some(3), "said\n"),
        "{err}"
    );
    let said = err
        .lines()
        .find(|line| line.contains("anyrig samples "))
        .expect(err);
    let id = said.split(' ').next_back().expect("an ID");
    assert_eq!(computer.cloud().left(), []);
    let all = computer.result(&["samples", id]);
    assert!(!all["samples"].as_array().expect("a list").is_empty());
}

#[test]
fn without_samples_it_says_how_to_get_some() {
    let computer = Computer::ready();
    let error = computer.refused(&["samples"], Cause::NotFound);
    assert!(
        error["fix"].as_str().expect("text").contains("--sample"),
        "{error}"
    );
    computer.up("demo", &[]);
    let ran = computer.result_of(&["exec", "demo", "--", "true"]);
    assert_eq!(ran["samples"], Value::Null);
    let id = ran["id"].as_str().expect("an ID");
    computer.refused(&["samples", id], Cause::NotFound);
    let (exit, _) = computer.json(&["samples", id, "--csv"]);
    assert_eq!(
        exit,
        i32::from(Cause::Usage.exit_code()),
        "it is one or the other"
    );
}
