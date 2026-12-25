//! A server's whole life through the real program, on the fake provider.

use std::{collections::BTreeMap, fs, thread};

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::computer::{Computer, text};

const HOUR: u64 = 360_000;

/// Every file in the home with what it holds. The database's side file for readers changes with each look,
/// and the socket of an open connection holds nothing.
fn files(computer: &Computer) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![computer.home()];
    while let Some(folder) = folders.pop() {
        for one in fs::read_dir(folder).expect("read") {
            let path = one.expect("read").path();
            let name = path.display().to_string();
            if path.is_dir() {
                folders.push(path);
            } else if !name.ends_with("-shm") && !name.ends_with("/socket") {
                found.insert(name, fs::read(path).expect("read"));
            }
        }
    }
    found
}

/// The answer holds all of this, and may hold more.
#[track_caller]
fn has(answer: &Value, expected: &Value) {
    for (key, value) in expected.as_object().expect("an object") {
        assert_eq!(&answer[key], value, "{key} of {answer}");
    }
}

/// What is left of the one cap.
fn left(usd: u64) -> Value {
    json!([{"account": null, "project": null, "span": "day", "cap": 10_000_000, "left": usd}])
}

#[test]
pub(crate) fn a_whole_life() {
    let computer = Computer::ready();
    let words = "up --type t3.small --for 2h --name demo --description trial --project weave \
                 --label run=7 --label kind=ci";
    let started = computer.result(&words.split(' ').collect::<Vec<_>>());
    let id = started["id"].as_str().expect("an ID");
    let mut same = json!({
        "id": id,
        "name": "demo",
        "description": "trial",
        "project": "weave",
        "labels": {"run": "7", "kind": "ci"},
        "account": "work",
        "region": "nowhere-1",
        "proved_end": "2026-01-01T02:00:00Z",
        "reserved_end": "2026-01-01T02:00:00Z",
        "most_it_can_cost": 2 * HOUR,
        "requester": started["requester"],
    });
    has(&started, &same);
    let now = json!({"outcome": "started", "caps": left(10_000_000 - 2 * HOUR), "settled": []});
    has(&started, &now);

    // The same words in both answers mean the same.
    computer.cloud().pass_time(SignedDuration::from_mins(90));
    let listed = computer.result(&["ps"]);
    has(&listed["servers"][0], &same);
    let now = json!({"state": "proved", "open": true, "cost_so_far": HOUR * 3 / 2, "mine": true});
    has(&listed["servers"][0], &now);

    // One hour later than the end it proved, and not than now.
    let longer = computer.result(&["extend", "demo", "--for", "1h"]);
    let expected = json!({
        "planned": false,
        "old_end": "2026-01-01T02:00:00Z",
        "new_end": "2026-01-01T03:00:00Z",
        "adds": HOUR,
        "most_it_can_cost": 3 * HOUR,
        "caps": left(10_000_000 - 3 * HOUR),
    });
    has(&longer, &expected);
    let there = computer.cloud().left();
    let ends: Vec<_> = there.iter().map(|one| one.end).collect();
    assert_eq!(ends, ["2026-01-01T03:00:00Z".parse().ok()]);

    ends_once(&computer, id);
    for key in ["proved_end", "reserved_end", "most_it_can_cost"] {
        same.as_object_mut().expect("an object").remove(key);
    }
    let past = computer.result(&["history"]);
    has(&past["servers"][0], &same);
    let now = json!({"state": "gone", "open": false, "cost_so_far": HOUR * 3 / 2});
    has(&past["servers"][0], &now);
}

/// A plan ends nothing, an end ends it, and asking again is fine.
fn ends_once(computer: &Computer, id: &str) {
    for (words, outcome, left) in [
        (&["down", "demo", "--dry-run"][..], "planned", 1),
        (&["down", "demo"], "ended", 0),
        (&["down", "demo"], "already-gone", 0),
        (&["down", id], "already-gone", 0),
    ] {
        let one = json!({"servers": [{"id": id, "name": "demo", "outcome": outcome}]});
        assert_eq!(computer.result(words), one, "{words:?}");
        assert_eq!(computer.cloud().left().len(), left, "{words:?}");
        assert_eq!(computer.result(&["ps"])["open_servers"], left);
    }
}

/// What a person reads says the same as what a program reads, and how to get into the server.
#[test]
fn the_text_says_the_price_the_end_and_what_is_left() {
    let computer = Computer::ready();
    let mut command = computer.command(&["up", "--type", "t3.small", "--for", "2h", "--yes"]);
    let output = command
        .env("TZ", "Asia/Kolkata")
        .output()
        .expect("it starts");
    assert!(output.status.success());
    let said = text(&output.stdout);
    for words in [
        "$0.36/h",
        "$0.72",
        "$9.28 of $10.00 for the last 24 hours, over all accounts together",
        "Thu 1 Jan 2026, 07:30, in 2h 00m",
        "It proved that it ends by itself",
        "Open a shell on it: anyrig ssh rec_",
    ] {
        assert!(said.contains(words), "{words}\n{said}");
    }
    let listed = computer.run(&["ps"]);
    let mut lines = text(&listed.stdout).lines();
    let (head, row) = (lines.next().expect("a head"), lines.next().expect("a row"));
    for (name, cell) in [
        ("State", "● running"),
        ("Time left", "2h 00m"),
        ("Cost so far", "$0.36"),
    ] {
        assert!(head.contains(name) && row.contains(cell), "{head}\n{row}");
    }
}

#[test]
fn a_dry_run_writes_nothing_and_asks_only_for_prices() {
    let computer = Computer::ready();
    let id = computer.up("first", &[]);
    // A start that stopped halfway, which a real start would settle first.
    drop(computer.until("start.pending", &["up", "--type", "t3.small", "--yes"]));
    let cloud = computer.cloud();
    // Any of these calls would fail.
    for operation in [
        Operation::Account,
        Operation::Start,
        Operation::Find,
        Operation::Look,
        Operation::ProveEnd,
        Operation::MoveEnd,
        Operation::End,
        Operation::IsGone,
    ] {
        cloud.make_trouble(operation, Trouble::Offline);
    }
    // The killed program left the database's log behind, and the next one that closes the database folds it in.
    computer.result(&["ps"]);
    let before = files(&computer);
    let plan = computer.result(&["up", "--type", "t3.small", "--dry-run"]);
    assert_eq!(plan["outcome"], "planned");
    assert_eq!(
        (&plan["id"], &plan["proved_end"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(plan["most_it_can_cost"], 4 * HOUR);
    // Four hours for each of the two before it, and for this one.
    assert_eq!(plan["caps"][0]["left"], 10_000_000 - 12 * HOUR);
    computer.result(&["extend", "first", "--for", "1h", "--dry-run"]);
    computer.result(&["down", &id, "--dry-run"]);
    computer.result(&["ps"]);
    computer.result(&["history"]);
    let after = files(&computer);
    let changed: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|name| before.get(*name) != after.get(*name))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
    // The price is asked for, and what stands in its way is said.
    cloud.make_trouble(Operation::Offers, Trouble::Offline);
    let (code, _) = computer.json(&["up", "--type", "t3.small", "--dry-run"]);
    assert_eq!(code, i32::from(Cause::Unreachable.exit_code()));
}

/// The records are compared with the provider before an extension too, and what has changed is said.
#[test]
fn an_extension_looks_first_how_the_other_servers_stand() {
    let computer = Computer::ready();
    let one = computer.up("one", &[]);
    let cloud = computer.cloud();
    cloud.end_in_console(&cloud.left()[0].id);
    assert_eq!(computer.result(&["ps"])["open_servers"], 1, "nobody knows");
    computer.up("two", &[]);
    assert_eq!(computer.result(&["ps"])["open_servers"], 1, "a start looks");
    let three = computer.up("three", &[]);
    let its = cloud.left().into_iter();
    let mut its = its.filter(|its| its.tag.as_ref().is_some_and(|tag| tag.as_str() == three));
    cloud.end_in_console(&its.next().expect("it runs").id);
    let longer = computer.run(&["extend", "two", "--for", "1h", "--yes"]);
    assert!(longer.status.success());
    let said = text(&longer.stderr);
    assert!(
        said.contains(&format!("server {three} was gone before its planned end")),
        "{said}"
    );
    assert!(!said.contains(&one), "{said}");
    assert_eq!(computer.result(&["ps"])["open_servers"], 1);
}

#[test]
pub(crate) fn the_same_key_gives_the_same_server_back() {
    let computer = Computer::ready();
    let words = [
        "up", "--type", "t3.small", "--key", "run-7", "--label", "run=7",
    ];
    // Two programs ask for it at the same moment.
    let answers: Vec<Value> = thread::scope(|scope| {
        let asks: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| computer.result(&words)))
            .collect();
        asks.into_iter()
            .map(|one| one.join().expect("no panic"))
            .collect()
    });
    assert_eq!(answers[0]["id"], answers[1]["id"]);
    let mut outcomes = [&answers[0]["outcome"], &answers[1]["outcome"]];
    outcomes.sort_by_key(|one| one.to_string());
    assert_eq!(outcomes, ["reused", "started"]);
    assert_eq!(computer.cloud().starts(), 1);

    let plan = computer.result(&[&words[..], &["--dry-run"]].concat());
    assert_eq!(
        (&plan["outcome"], &plan["id"]),
        (&json!("planned"), &answers[0]["id"])
    );
    computer.refused(
        &[&words[..5], &["--label", "run=8", "--yes"]].concat(),
        Cause::KeyTaken,
    );

    // A person saw that nothing new starts. The server ends before the program looks for it.
    let ask = [&words[..], &["--yes"]].concat();
    let paused = computer.until("up.agreed", &ask);
    computer.result(&["down", "--label", "run=7"]);
    let output = paused.finish();
    assert_eq!(
        output.status.code(),
        Some(i32::from(Cause::NotFound.exit_code()))
    );
    assert_eq!(computer.cloud().starts(), 1);
}

#[test]
pub(crate) fn two_programs_never_share_the_same_room() {
    let computer = Computer::ready();
    crate::write_config(
        &computer,
        &crate::computer::CONFIG.replace("day = 10", "day = 2"),
    );
    let words = ["up", "--type", "t3.small"];
    let codes: Vec<i32> = thread::scope(|scope| {
        let asks: Vec<_> = (0..3)
            .map(|_| scope.spawn(|| computer.json(&words).0))
            .collect();
        asks.into_iter()
            .map(|one| one.join().expect("no panic"))
            .collect()
    });
    let full = i32::from(Cause::CapReached.exit_code());
    assert_eq!(
        codes.iter().filter(|code| **code == 0).count(),
        1,
        "{codes:?}"
    );
    assert_eq!(
        codes.iter().filter(|code| **code == full).count(),
        2,
        "{codes:?}"
    );
    assert_eq!(computer.cloud().left().len(), 1);
}

#[test]
fn a_start_settles_first_what_a_stopped_program_left() {
    let computer = Computer::ready();
    drop(computer.until("start.pending", &["up", "--type", "t3.small", "--yes"]));
    let listed = computer.result(&["ps"]);
    assert_eq!(listed["servers"][0]["state"], "pending");
    assert!(text(&computer.run(&["ps"]).stdout).contains("not proved"));
    let started = computer.result(&["up", "--type", "t3.small"]);
    let left = &listed["servers"][0]["id"];
    let settled = json!([{"id": left, "outcome": "ended", "problem": null, "kept": null}]);
    assert_eq!(started["settled"], settled);
    assert_eq!(computer.cloud().left().len(), 1);
}

#[test]
fn a_list_is_narrowed_and_says_what_it_leaves_out() {
    let computer = Computer::ready();
    let project = |name: &str| {
        computer.project(&format!("name = \"{name}\"\nproviders = [\"fake\"]\n"));
    };
    let ids = [
        computer.up(
            "one",
            &[
                "--label",
                "run=7",
                "--label",
                "kind=ci",
                "--project",
                "weave",
            ],
        ),
        {
            project("loom");
            computer.up("two", &["--label", "run=7"])
        },
        computer.up("three", &[]),
    ];
    let names = |words: &[&str]| {
        let all = computer.result(words);
        let servers = all["servers"].as_array().expect("a list").iter();
        let mut names: Vec<_> = servers
            .map(|one| one["name"].as_str().expect("a name").to_owned())
            .collect();
        names.sort();
        names.join(" ")
    };
    let fits = |list: &str, more: &[&str], expected: &str| {
        assert_eq!(
            names(&[&[list], more].concat()),
            expected,
            "{list} {more:?}"
        );
    };
    for list in ["ps", "history"] {
        fits(list, &[], "one three two");
        fits(list, &["--label", "run=7"], "one two");
        fits(list, &["--label", "run=7", "--label", "kind=ci"], "one");
        fits(list, &["--label", "run=7", "--label", "kind=no"], "");
        fits(list, &["--project", "weave"], "one");
        fits(list, &["--account", "work"], "one three two");
        fits(list, &["--account", "other"], "");
        if list == "ps" {
            assert_eq!(
                computer.result(&["ps", "--label", "run=8"])["open_servers"],
                3
            );
            let said = computer.run(&["ps", "--label", "run=7"]);
            assert!(
                text(&said.stdout).contains("Open servers that do not fit what was asked for: 1.")
            );
            for id in &ids {
                computer.result(&["down", id]);
            }
        }
    }
    computer.cloud().pass_time(SignedDuration::from_hours(48));
    computer.up("four", &[]);
    computer.result(&["down", "four"]);
    fits("history", &["--since", "24h"], "four");
    fits("history", &["--since", "3d"], "four one three two");
    fits("history", &["--since", "2026-01-02"], "four");
}
