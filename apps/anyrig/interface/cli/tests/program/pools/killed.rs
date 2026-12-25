//! A program that is killed at any step of a pool. There are never more servers than somebody agreed to, and none is
//! left that nobody finds.

use serde_json::json;

use anyrig_fake::{Operation, Trouble};

use super::{MINUTE, OF_A_START, Ready};

const ON: [&str; 4] = ["pools", "on", "ci", "--yes"];

impl Ready {
    /// Somebody turns it off, and time passes until nothing can come any more.
    #[track_caller]
    fn is_ended(&self, step: &str) {
        for _ in 0..8 {
            self.computer.a_while_later();
            self.computer.json(&["pools", "off", "ci", "--yes"]);
            if self.pool()["state"] == "off" && self.servers().is_empty() {
                break;
            }
            self.computer.cloud().pass_time(MINUTE * 30);
        }
        self.is_over(step);
        self.computer.cloud().pass_time(MINUTE * 180);
        self.computer.a_while_later();
        self.is_over(step);
    }
}

#[test]
fn a_fill_that_is_killed_anywhere_never_makes_one_too_many() {
    for step in ["pool.filling"]
        .into_iter()
        .chain(OF_A_START)
        .chain(["pool.filled"])
    {
        let ready = Ready::new("20", "ready = 2");
        ready.dies_at(step, &ON);
        ready.has_at_most(2, step);
        for _ in 0..3 {
            ready.computer.cloud().pass_time(MINUTE);
            ready.looks();
            ready.has_at_most(2, step);
        }
        ready.is_ended(step);
    }
}

/// The one that was taken belongs to somebody, and two wait again at most.
#[test]
fn a_refill_that_is_killed_anywhere_never_makes_one_too_many() {
    for step in ["pool.filling"]
        .into_iter()
        .chain(OF_A_START)
        .chain(["pool.filled"])
    {
        let ready = Ready::new("20", "ready = 2");
        ready.on();
        ready.takes(&["--name", "mine"]);
        ready.computer.a_while_later();
        ready.dies_at(step, &ON);
        for _ in 0..3 {
            ready.has_at_most(3, step);
            ready.computer.cloud().pass_time(MINUTE);
            ready.looks();
        }
        ready.has_at_most(3, step);
        ready.computer.result(&["down", "mine"]);
        ready.is_ended(step);
    }
}

/// Whoever took it had no answer yet. It is out of the pool, stands in every list, and ends by itself.
#[test]
fn a_request_that_is_killed_leaves_a_server_that_everybody_sees() {
    let ready = Ready::new("20", "ready = 2");
    ready.on();
    drop(ready.computer.until(
        "pool.taken",
        &[
            "up", "--pool", "ci", "--name", "mine", "--key", "k", "--json",
        ],
    ));
    let ps = ready.computer.result(&["ps"]);
    let named = |one: &serde_json::Value| one["name"] == "mine";
    assert!(
        ps["servers"].as_array().expect("a list").iter().any(named),
        "{ps}"
    );
    assert_eq!(ready.pool()["ready"], 1);
    // The same request gets it.
    let again = ready.takes(&["--name", "mine", "--key", "k"]);
    assert_eq!(again["name"], "mine", "{again}");
    assert_eq!(ready.computer.cloud().starts(), 2);
    ready.computer.result(&["down", "mine"]);
    ready.is_ended("a request");
}

#[test]
fn an_end_that_is_killed_anywhere_is_finished_later() {
    for step in [
        "pool.ending",
        "end.recorded",
        "end.asked",
        "end.gone",
        "end.closed",
    ] {
        let ready = Ready::new("20", "ready = 2");
        ready.on();
        drop(ready.computer.until(step, &["pools", "off", "ci", "--yes"]));
        assert_ne!(ready.pool()["state"], "on", "{step}");
        // Nobody gets one that is being ended.
        let asked = ready.up(&["--name", "mine"]);
        assert!(!asked.status.success(), "{step}: {asked:?}");
        ready.is_ended(step);
        assert_eq!(ready.computer.cloud().starts(), 2, "{step}");
    }
}

#[test]
fn a_waiting_server_that_refuses_to_end_keeps_its_pool_in_sight() {
    let ready = Ready::new("20", "ready = 2");
    ready.on();
    let cloud = ready.computer.cloud();
    for _ in 0..60 {
        cloud.make_trouble(Operation::End, Trouble::NotAllowed);
    }
    let (code, answer) = ready.computer.json(&["pools", "off", "ci", "--yes"]);
    assert_ne!(code, 0, "{answer}");
    let pool = ready.pool();
    assert_eq!(pool["state"], "turning-off", "{pool}");
    assert!(pool["why"].is_string(), "{pool}");
    cloud.forget_troubles();
    ready.is_ended("the end");
}

/// Nobody is there for a day: no program, no service. What waited has ended by itself, and nothing was started.
#[test]
fn without_a_service_for_a_day_nothing_waits_any_more() {
    let ready = Ready::new("20", "ready = 2");
    ready.on();
    ready.computer.cloud().pass_time(MINUTE * 60 * 24);
    assert_eq!(ready.computer.cloud().left(), []);
    ready.computer.a_while_later();
    assert_eq!(ready.pool()["ready"], 0);
    ready.is_ended("a day");
    assert_eq!(ready.computer.cloud().starts(), 2);
}

/// The service fills it up, dies anywhere, and the next one makes no server too many.
#[test]
fn a_service_that_is_killed_while_it_fills_leaves_two_at_most() {
    for step in ["pool.filling", "start.asked", "start.marked", "pool.filled"] {
        let ready = Ready::watched("20", "ready = 2");
        ready.on();
        ready.kills_the_service();
        let first = ready.takes(&["--name", "mine"]);
        assert_eq!(first["outcome"], "taken", "{first}");
        ready.kills_the_service();
        let mut service =
            ready
                .computer
                .will_wait("--default-signal=INT,HUP", step, &["service", "run"]);
        service.arrives();
        service.process.kill().expect("killed");
        service.process.wait().expect("ended");
        ready.has_at_most(3, step);
        ready.computer.run(&["ps"]);
        ready.comes_by_itself("two that wait", || {
            ready.has_at_most(3, step);
            ready.pool()["ready"] == json!(2)
        });
        ready.computer.result(&["down", "mine"]);
        ready.is_ended(step);
    }
}
