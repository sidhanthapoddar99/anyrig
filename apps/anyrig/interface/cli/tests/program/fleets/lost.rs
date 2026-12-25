//! Servers that go before their time, and providers that say nothing.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_fake::{Operation, Trouble};
use serde_json::{Value, json};

use super::{MINUTE, Many, tasks};

/// How often each task began, by its number.
fn times(many: &Many) -> BTreeMap<String, usize> {
    let mut times = BTreeMap::new();
    for line in many.began() {
        let task = line.split(' ').next().unwrap_or_default().to_owned();
        *times.entry(task).or_default() += 1;
    }
    times
}

/// Ten servers, a hundred tasks, and two servers that the provider takes in the middle.
#[test]
fn a_fleet_of_ten_loses_two_and_replaces_them_and_no_task_has_two_results() {
    let many = Many::new();
    let list = many.list(100);
    many.start(
        "10",
        &["--max-usd", "20", "--replace", "2", "--tasks", &list],
    );
    many.begins(10);
    many.computer.cloud().pass_time(MINUTE * 10);
    many.takes_back(3);
    many.takes_back(7);
    // One in each look, because a provider that takes many back would take the new ones too.
    many.looks();
    many.has_at_most(9, "one is replaced");
    many.looks();
    assert_eq!(many.servers().len(), 10);
    assert_eq!(many.computer.cloud().starts(), 12);
    let fleet = many.show();
    assert_eq!(
        (&fleet["lost"], &fleet["replaced"], &fleet["running"]),
        (&json!(2), &json!(2), &json!(10)),
        "{fleet}"
    );
    many.ends_with(0);
    let (code, fleet) = many.waits();
    assert_eq!(code, 1, "two are lost, and it says so");
    let of = &fleet["tasks"];
    assert_eq!(
        (&of["done"], &of["lost"], &of["left"]),
        (&json!(98), &json!(2), &json!(0)),
        "{of}"
    );
    let lost: Vec<_> = tasks(&fleet)
        .into_iter()
        .filter(|(_, state)| state == "lost")
        .collect();
    assert_eq!(lost.len(), 2);
    for task in fleet["task_list"].as_array().expect("a list") {
        let is_lost = task["state"] == "lost";
        assert!(!is_lost || task["why"].is_string(), "{task}");
    }
    let times = times(&many);
    assert_eq!(times.len(), 100, "every task began");
    assert!(
        times.values().all(|one| *one == 1),
        "and none began twice: {times:?}"
    );
    many.is_over("the end");
    assert_eq!(
        many.computer.cloud().starts(),
        12,
        "nothing more was started"
    );
}

/// Only a person can say that a half-done task may be done again.
#[test]
fn a_lost_task_runs_again_only_when_somebody_said_so() {
    let many = Many::new();
    let list = many.list(4);
    many.start("2", &["--max-usd", "5", "--repeat-lost", "--tasks", &list]);
    many.begins(2);
    many.computer.cloud().pass_time(MINUTE);
    many.takes_back(1);
    many.looks();
    many.ends_with(0);
    let (code, fleet) = many.waits();
    assert_eq!((code, &fleet["tasks"]["done"]), (0, &json!(4)), "{fleet}");
    let times = times(&many);
    assert_eq!(
        times.values().sum::<usize>(),
        5,
        "one of them again: {times:?}"
    );
    let on: BTreeSet<_> = many.began().into_iter().collect();
    assert_eq!(on.len(), 5, "and not where it was lost: {on:?}");
    assert_eq!(
        many.computer.cloud().starts(),
        2,
        "nobody allowed another server"
    );
    many.is_over("the end");
}

/// It costs what is agreed and no more: the lost one gives back what it did not use, and that has to be enough.
#[test]
fn a_lost_server_is_replaced_only_when_the_limit_has_room_for_it() {
    // Each one counts for an hour at least, so the lost one is 0.36, the other one is 0.72, and an hour and a half more
    // is 0.54.
    for (limit, minutes, starts) in [("1.62", 30, 3), ("1.61", 30, 2), ("5", 61, 2)] {
        let many = Many::new();
        many.start(
            "2",
            &["--max-usd", limit, "--replace", "1", "--keep", "--each"],
        );
        many.begins(2);
        many.computer.cloud().pass_time(MINUTE * minutes);
        many.takes_back(2);
        many.looks();
        many.looks();
        let fleet = many.show();
        assert_eq!(
            many.computer.cloud().starts(),
            starts,
            "{limit}, {minutes}: {fleet}"
        );
        let most = |name: &str| fleet[name].as_u64().expect("a number");
        assert!(
            most("cost_so_far") + most("still_reserved") <= most("max_usd"),
            "{fleet}"
        );
        many.computer.result(&["fleets", "end", "bench", "--yes"]);
        many.is_over(limit);
    }
}

/// What nobody can see is not lost. Another server beside it would be one more than somebody agreed to.
#[test]
fn a_provider_that_says_nothing_for_an_hour_causes_no_start() {
    let many = Many::new();
    many.start(
        "2",
        &["--max-usd", "9", "--replace", "2", "--keep", "--each"],
    );
    many.begins(2);
    let cloud = many.computer.cloud();
    for operation in [
        Operation::Look,
        Operation::LookMany,
        Operation::Find,
        Operation::IsGone,
        Operation::LastsUntil,
        Operation::WhyGone,
    ] {
        for _ in 0..200 {
            cloud.make_trouble(operation, Trouble::Offline);
        }
    }
    for _ in 0..4 {
        cloud.pass_time(MINUTE * 14);
        many.looks();
        assert_eq!(cloud.starts(), 2);
    }
    cloud.forget_troubles();
    many.looks();
    let fleet = many.show();
    assert_eq!(
        (&fleet["lost"], &fleet["running"]),
        (&json!(0), &json!(2)),
        "{fleet}"
    );
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
    many.is_over("the end");
}

/// A provider without room is not asked for ever.
#[test]
fn after_three_starts_that_gave_none_it_stops_and_says_so() {
    let many = Many::new();
    many.start(
        "2",
        &[
            "--max-usd",
            "20",
            "--replace",
            "2",
            "--keep",
            "--each",
            "--for",
            "9h",
        ],
    );
    many.begins(2);
    many.computer.cloud().pass_time(MINUTE);
    many.takes_back(1);
    let cloud = many.computer.cloud();
    for _ in 0..50 {
        cloud.make_trouble(Operation::Start, Trouble::NoCapacity);
    }
    let mut why = Value::Null;
    for _ in 0..12 {
        many.looks();
        cloud.pass_time(MINUTE * 20);
        why = many.show()["why"].clone();
    }
    let why = why.as_str().expect("words");
    assert!(why.contains("3 starts in a row gave none"), "{why}");
    let tried = 50 - cloud.waiting(Operation::Start);
    assert_eq!(tried, 3);
    many.has_at_most(1, "the other one goes on");
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
    many.is_over("the end");
}

/// Somebody ended it on purpose, so nobody starts another one for it.
#[test]
fn a_member_that_a_person_ended_is_not_replaced() {
    let many = Many::new();
    many.start(
        "3",
        &["--max-usd", "9", "--replace", "2", "--keep", "--each"],
    );
    many.begins(3);
    many.computer.result(&["down", "bench-2", "--yes"]);
    many.looks();
    many.looks();
    assert_eq!(many.computer.cloud().starts(), 3);
    assert_eq!(many.show()["lost"], 0);
    many.computer.result(&["fleets", "end", "bench", "--yes"]);
    many.is_over("the end");
}

/// One start of many gives fewer than were asked for.
#[test]
fn a_start_that_brings_too_few_ends_all_of_them() {
    for (at_least, stays) in [("2", true), ("3", false)] {
        let many = Many::new();
        many.computer
            .cloud()
            .make_trouble(Operation::Start, Trouble::NoCapacity);
        let script = many.script();
        let more = ["--max-usd", "9", "--at-least", at_least, "--keep", "--each"];
        let (code, answer) = many.computer.json_of(&Many::words("3", &more, &script));
        assert_eq!(code == 0, stays, "{answer}");
        many.has_at_most(if stays { 2 } else { 0 }, at_least);
        if stays {
            many.computer.result(&["fleets", "end", "bench", "--yes"]);
        }
        many.is_over(at_least);
    }
}
