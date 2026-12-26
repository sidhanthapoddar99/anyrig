//! A fleet where nothing goes wrong, and what its start refuses.

use std::{collections::BTreeSet, fs};

use anyrig_types::cause::Cause;
use serde_json::json;

use super::Many;
use crate::computer::text;

#[test]
fn a_fleet_does_its_work_on_every_server_and_ends_them_all() {
    let many = Many::new();
    let fleet = many.start("3", &["--max-usd", "3", "--each"]);
    assert_eq!(
        (&fleet["running"], &fleet["state"]),
        (&json!(3), &json!("running"))
    );
    many.begins(3);
    let on: BTreeSet<_> = many.began().into_iter().collect();
    assert_eq!(on.len(), 3, "each on a server of its own: {on:?}");
    many.ends_with(0);
    let (code, fleet) = many.waits();
    assert_eq!((code, &fleet["tasks"]["done"]), (0, &json!(3)), "{fleet}");
    many.is_over("the end");
    assert_eq!(many.computer.cloud().starts(), 3);
    let job = fleet["task_list"][0]["job"].as_str().expect("a job");
    let output = many.computer.run(&["jobs", "output", job]);
    assert!(text(&output.stdout).starts_with("task"), "{output:?}");
}

/// Its last word is the line of the file, whatever stands in it, and what it leaves comes to a folder of its own.
#[test]
fn each_line_of_a_file_is_done_once_and_its_files_come_here() {
    let many = Many::new();
    let list = many.list(7);
    let into = many.file("results").display().to_string();
    let push = many.file("code");
    fs::create_dir(&push).expect("made");
    fs::write(push.join("a file"), "code").expect("written");
    fs::write(push.join(".env"), "SECRET=1").expect("written");
    let push = push.display().to_string();
    let more = [
        "--max-usd",
        "3",
        "--tasks",
        &list,
        "--push",
        &push,
        "--pull",
        "result",
        "--into",
        &into,
    ];
    many.ends_with(0);
    many.start("2", &more);
    let (code, fleet) = many.waits();
    assert_eq!((code, &fleet["tasks"]["done"]), (0, &json!(7)), "{fleet}");
    let mut began: Vec<_> = many
        .began()
        .iter()
        .map(|one| one.split(' ').next().unwrap_or("").to_owned())
        .collect();
    began.sort();
    assert_eq!(
        began,
        (1..=7).map(|one| one.to_string()).collect::<Vec<_>>()
    );
    for one in 1..=7 {
        let its = many.file("results").join(one.to_string()).join("result");
        assert_eq!(
            fs::read_to_string(&its).expect("it came"),
            format!("{one}\n")
        );
        let job = fleet["task_list"][one - 1]["words"]
            .as_array()
            .expect("words")
            .last()
            .cloned();
        assert_eq!(job, Some(json!(format!("t{one}"))));
    }
    many.is_over("the end");
}

#[test]
fn a_command_that_fails_runs_again_only_when_somebody_said_so() {
    for (more, runs) in [(&[][..], 1), (&["--retries", "2"][..], 3)] {
        let many = Many::new();
        many.ends_with(4);
        many.start("1", &[&["--max-usd", "3", "--each"][..], more].concat());
        let (code, fleet) = many.waits();
        assert_eq!((code, &fleet["tasks"]["failed"]), (1, &json!(1)), "{fleet}");
        assert_eq!(fleet["task_list"][0]["code"], 4);
        assert_eq!(many.began().len(), runs, "{more:?}");
        many.is_over("the end");
    }
}

/// Without work it stays until its end or until somebody ends it.
#[test]
fn a_fleet_without_work_is_ended_by_its_name() {
    let many = Many::new();
    let words = [
        "fleets",
        "start",
        "bench",
        "--type",
        "t3.small",
        "--count",
        "2",
        "--max-usd",
        "3",
        "--yes",
    ];
    many.computer.result(&words);
    assert_eq!(many.servers().len(), 2);
    let ran = many.computer.run(&["exec", "bench-1", "--", "true"]);
    assert!(ran.status.success(), "{ran:?}");
    let again = many.refused(&words, Cause::KeyTaken);
    assert!(
        again["message"].as_str().expect("words").contains("bench"),
        "{again}"
    );
    let list = text(&many.computer.run(&["fleets"]).stdout).to_owned();
    assert!(
        list.contains("bench") && list.contains("no tasks"),
        "{list}"
    );
    let ended = many.computer.result(&["fleets", "end", "bench", "--yes"]);
    assert_eq!(ended["fleet"]["state"], "gone", "{ended}");
    many.is_over("the end");
    // What is gone has no time left, and a second end says once that there is nothing to do.
    let again = many.computer.run(&["fleets", "end", "bench", "--yes"]);
    let said = text(&again.stdout);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(
        said.matches("State ").count(),
        2,
        "one fleet and one list: {said}"
    );
    assert!(!said.contains("Ends in"), "{said}");
    // A random server ID can itself contain a duration such as "1h".
    for name in ["bench-1", "bench-2"] {
        let row = said
            .lines()
            .find(|line| line.split_whitespace().next() == Some(name))
            .unwrap_or_else(|| panic!("missing {name} in {said}"));
        let cells: Vec<_> = row.split_whitespace().collect();
        assert_eq!(cells.len(), 5, "{row}");
        assert_eq!(cells[3], "-", "{row}");
    }
    assert!(
        text(&again.stderr).contains("it was gone already"),
        "{again:?}"
    );
    // Its name is free again.
    many.computer.result(&words);
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
}

/// The limit holds for all that it may ever cost, and it is looked at before anything starts.
#[test]
fn a_start_is_refused_before_anything_runs() {
    let many = Many::new();
    let start = ["fleets", "start", "bench", "--type", "t3.small", "--yes"];
    for (more, cause) in [
        (&["--count", "10", "--max-usd", "1"][..], Cause::CapReached),
        (&["--count", "51", "--max-usd", "30"], Cause::Usage),
        (&["--count", "2", "--max-usd", "3", "--each"], Cause::Usage),
        (
            &["--count", "2", "--at-least", "3", "--max-usd", "3"],
            Cause::Usage,
        ),
        (
            &["--count", "2", "--max-usd", "3", "--tasks", "/nowhere"],
            Cause::Usage,
        ),
    ] {
        let why = many.refused(&[&start[..], more].concat(), cause);
        assert_ne!(why["fix"], json!(""), "{why}");
    }
    let dry = [
        "fleets",
        "start",
        "bench",
        "--type",
        "t3.small",
        "--count",
        "2",
        "--max-usd",
        "3",
        "--dry-run",
    ];
    let plan = many.computer.result(&dry);
    assert_eq!(plan["planned"], true, "{plan}");
    let words = text(&many.computer.run(&dry).stdout).to_owned();
    assert!(words.contains("$3.00"), "{words}");
    assert_eq!(many.computer.cloud().starts(), 0);
    assert_eq!(
        many.computer.result(&["fleets", "--all"])["fleets"],
        json!([])
    );
}

/// A task that waits needs it. Once all are through it is nowhere, and until then nobody is shown it.
#[test]
fn a_secret_of_a_task_is_never_shown_and_goes_with_the_last_task() {
    const SECRET: &str = "nobody may/read this";
    let many = Many::new();
    let (list, got) = (many.list(3), many.file("got"));
    let script = format!(
        "printf '%s\\n' \"$2\" >>'{}'; {}",
        got.display(),
        many.script()
    );
    let more = ["--max-usd", "3", "--tasks", &list];
    let words = [
        &Many::words("1", &more, &script)[..],
        &["--password", SECRET],
    ]
    .concat();
    let started = many.computer.result_of(&words);
    assert!(!started.to_string().contains(SECRET), "{started}");
    many.ends_with(0);
    let (code, fleet) = many.waits();
    assert_eq!((code, &fleet["tasks"]["done"]), (0, &json!(3)), "{fleet}");
    let first = &fleet["task_list"][0]["words"];
    assert_eq!(
        (&first[5], &first[6]),
        (&json!("[secret]"), &json!("t1")),
        "{first}"
    );
    let got = fs::read_to_string(got).expect("they ran");
    assert_eq!(got.lines().collect::<Vec<_>>(), [SECRET; 3]);
    many.is_over("the end");
    assert_eq!(
        many.computer.files_with(SECRET),
        Vec::<std::path::PathBuf>::new()
    );
}
