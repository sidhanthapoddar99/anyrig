//! A program that is killed at any step of a fleet. Whoever looks next finds all of its servers: never more than
//! somebody agreed to, and none that its fleet does not know.

use std::collections::BTreeSet;

use anyrig_fake::{Operation, Trouble};
use serde_json::json;

use super::{MINUTE, Many};
use crate::computer::{Computer, with_each};

/// Every step of the start of one server.
const OF_A_START: [&str; 9] = [
    "start.recorded",
    "start.proof-written",
    "start.keys-made",
    "start.asked",
    "start.id-written",
    "start.pending",
    "start.answered",
    "start.proved",
    "start.marked",
];

impl Many {
    /// Every server at the provider stands in the fleet that is shown.
    #[track_caller]
    fn knows_all(&self, step: &str) {
        let fleet = self.show();
        let all = self.computer.result(&["ps"]);
        let known: BTreeSet<_> = fleet["members"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|one| one["id"].to_string())
            .collect();
        for server in all["servers"].as_array().expect("a list") {
            assert!(
                known.contains(&server["id"].to_string()),
                "{step}: {server}"
            );
            assert_eq!(server["started_for"]["name"], "bench", "{step}: {server}");
        }
        assert!(self.servers().len() <= known.len(), "{step}: {fleet}");
    }

    /// Somebody ends it, and time passes until nothing can come any more.
    #[track_caller]
    fn is_ended(&self, step: &str) {
        for _ in 0..8 {
            self.computer.a_while_later();
            self.computer.json(&["fleets", "end", "bench", "--yes"]);
            if self.computer.result(&["fleets"])["fleets"] == json!([]) {
                break;
            }
            self.computer.cloud().pass_time(MINUTE * 30);
        }
        self.is_over(step);
    }
}

#[test]
fn a_start_that_is_killed_anywhere_starts_none_twice_and_loses_none() {
    let steps = [&["fleet.recorded"][..], &OF_A_START, &["fleet.started"]].concat();
    with_each(&steps, |step| {
        let many = Many::new();
        let script = many.script();
        many.is_killed(
            step,
            &Many::words("4", &["--max-usd", "9", "--each"], &script),
        );
        many.has_at_most(4, step);
        for _ in 0..3 {
            many.looks_or_is_gone();
            many.computer.cloud().pass_time(MINUTE);
            many.has_at_most(4, step);
        }
        assert!(many.computer.cloud().starts() <= 4, "{step}");
        many.knows_all(step);
        many.is_ended(step);
        many.computer.cloud().pass_time(MINUTE * 180);
        many.is_over(step);
    });
}

impl Many {
    /// A look that may find that the fleet is over.
    fn looks_or_is_gone(&self) {
        if self.computer.result(&["fleets"])["fleets"] != json!([]) {
            self.looks();
        }
    }
}

/// No task is lost and none runs twice, wherever the program dies that hands them out.
#[test]
fn a_look_that_is_killed_at_any_change_of_the_tasks_does_each_of_them_once() {
    let at_the_start = ["fleet.task-taken", "job.recorded", "job.asked", "job.begun"];
    let later = [
        "job.seen",
        "job.fetched",
        "pull.placed",
        "fleet.task-heard",
        "end.recorded",
        "end.asked",
        "end.closed",
    ];
    with_each(&[&at_the_start[..], &later].concat(), |step| {
        let many = Many::new();
        let list = many.list(5);
        let into = many.file("into").display().to_string();
        let more = [
            "--max-usd",
            "9",
            "--tasks",
            &list,
            "--pull",
            "result",
            "--into",
            &into,
        ];
        many.ends_with(0);
        let script = many.script();
        let words = Many::words("2", &more, &script);
        if at_the_start.contains(step) {
            many.is_killed(step, &words);
        } else {
            many.computer.result_of(&words);
            many.is_killed(step, &["fleets", "wait", "bench", "--json"]);
        }
        let (code, fleet) = many.waits();
        assert_eq!(
            (code, &fleet["tasks"]["done"]),
            (0, &json!(5)),
            "{step}: {fleet}"
        );
        let mut began = many.began();
        began.sort();
        assert_eq!(began.len(), 5, "{step}: {began:?}");
        for one in 1..=5 {
            let its = many.file("into").join(one.to_string()).join("result");
            assert_eq!(
                std::fs::read_to_string(its).ok(),
                Some(format!("{one}\n")),
                "{step}"
            );
        }
        assert_eq!(many.computer.cloud().starts(), 2, "{step}");
        many.is_over(step);
    });
}

/// The heart of it: a lost server, and the program that starts another one dies anywhere.
#[test]
fn a_replacement_that_is_killed_anywhere_never_makes_one_too_many() {
    let steps = [&["fleet.replacing"][..], &OF_A_START, &["fleet.replaced"]].concat();
    with_each(&steps, |step| {
        let many = Many::new();
        many.start(
            "3",
            &["--max-usd", "9", "--replace", "1", "--keep", "--each"],
        );
        many.begins(3);
        many.computer.cloud().pass_time(MINUTE);
        many.takes_back(2);
        many.is_killed(step, &["fleets", "wait", "bench", "--json"]);
        many.has_at_most(3, step);
        for _ in 0..4 {
            many.looks();
            many.has_at_most(3, step);
            many.computer.cloud().pass_time(MINUTE);
        }
        let fleet = many.show();
        assert!(fleet["replaced"].as_u64() <= Some(1), "{step}: {fleet}");
        many.knows_all(step);
        many.is_ended(step);
    });
}

/// While one program starts a server for a lost one, another one that looks does nothing.
#[test]
fn two_programs_at_once_start_one_server() {
    with_each(
        &["fleet.replacing", "start.asked", "fleet.replaced"],
        |step| {
            let many = Many::new();
            many.start(
                "2",
                &["--max-usd", "9", "--replace", "2", "--keep", "--each"],
            );
            many.begins(2);
            many.takes_back(1);
            let words = ["fleets", "wait", "bench", "--json"];
            let first = many.computer.until(step, &words);
            many.computer.a_while_later();
            let mut other = many.computer.command(&words).spawn().expect("it starts");
            std::thread::sleep(std::time::Duration::from_millis(1500));
            other.kill().expect("killed");
            other.wait().expect("ended");
            many.has_at_most(2, step);
            drop(first);
            many.looks();
            many.has_at_most(2, step);
            many.is_ended(step);
            assert!(many.computer.cloud().starts() <= 4, "{step}");
        },
    );
}

/// The end is written down first, so whoever looks next goes on with it.
#[test]
fn an_end_that_is_killed_anywhere_is_finished_by_the_next_look() {
    let steps = [
        "fleet.ending",
        "end.recorded",
        "end.asked",
        "end.gone",
        "end.closed",
    ];
    with_each(&steps, |step| {
        let many = Many::new();
        many.start(
            "3",
            &["--max-usd", "9", "--replace", "2", "--keep", "--each"],
        );
        many.is_killed(step, &["fleets", "end", "bench", "--yes"]);
        many.takes_what_is_left_of(step);
        assert_eq!(
            many.computer.cloud().starts(),
            3,
            "{step}: an end replaces nothing"
        );
        many.is_over(step);
    });
}

impl Many {
    /// Only looks from here on. Nobody asks for the end a second time.
    fn takes_what_is_left_of(&self, step: &str) {
        for _ in 0..4 {
            self.looks_or_is_gone();
        }
        assert_eq!(
            self.computer.result(&["fleets"])["fleets"],
            json!([]),
            "{step}"
        );
    }
}

/// One server refuses to end. The others go, the fleet stays open for it and says why, and it goes in the end.
#[test]
fn a_member_that_refuses_to_end_keeps_its_fleet_open() {
    let many = Many::new();
    many.start("3", &["--max-usd", "9", "--keep", "--each"]);
    let cloud = many.computer.cloud();
    // For more than all the tries of one command.
    for _ in 0..60 {
        cloud.make_trouble(Operation::End, Trouble::NotAllowed);
    }
    let (code, answer) = many.computer.json(&["fleets", "end", "bench", "--yes"]);
    assert_ne!(code, 0, "{answer}");
    let fleet = many.show();
    assert_eq!(fleet["state"], "ending", "{fleet}");
    assert!(
        fleet["why"]
            .as_str()
            .is_some_and(|why| why.contains("may still cost money")),
        "{fleet}"
    );
    let listed = many.computer.run(&["fleets"]);
    assert!(
        crate::computer::text(&listed.stdout).contains("may still cost money"),
        "{listed:?}"
    );
    cloud.forget_troubles();
    many.looks();
    many.is_over("the end");
}

/// Nobody is there any more, neither a program nor the service. Every server ends by itself.
#[test]
fn a_fleet_that_nobody_looks_after_ends_by_itself() {
    let many = Many::new();
    many.start(
        "3",
        &["--max-usd", "9", "--replace", "2", "--keep", "--each"],
    );
    many.computer.cloud().pass_time(MINUTE * 125);
    assert_eq!(many.computer.cloud().left(), []);
    many.looks();
    many.is_over("the end");
    assert_eq!(many.computer.cloud().starts(), 3);
}

/// The service carries it on, dies in the middle, and the next one goes on.
#[test]
fn the_service_does_the_work_and_may_die_in_between() {
    let many = Many::watched();
    let list = many.list(12);
    many.start("3", &["--max-usd", "9", "--replace", "1", "--tasks", &list]);
    many.begins(3);
    many.takes_back(2);
    let is_so = |computer: &Computer| computer.cloud().starts() == 4;
    many.comes_by_itself("a server for the lost one", || is_so(&many.computer));
    many.kills_the_service();
    many.ends_with(0);
    many.computer.run(&["fleets"]);
    many.comes_by_itself("the end of its servers", || many.servers().is_empty());
    many.comes_by_itself("the end of the fleet", || {
        many.computer.result(&["fleets"])["fleets"] == json!([])
    });
    let fleet = many.show();
    assert_eq!(
        (&fleet["tasks"]["done"], &fleet["tasks"]["lost"]),
        (&json!(11), &json!(1)),
        "{fleet}"
    );
    assert_eq!(many.began().len(), 12);
    assert_eq!(many.computer.cloud().starts(), 4);
}
