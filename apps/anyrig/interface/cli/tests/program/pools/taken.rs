//! Whoever asks gets a server that waits, and the pool fills the gap under its limit.

use std::collections::BTreeSet;

use anyrig_fake::{Operation, Trouble};
use serde_json::{Value, json};

use super::{MINUTE, Ready, at_once};
use crate::computer::{text, write_config};

#[test]
fn a_request_takes_a_ready_server_and_the_pool_fills_up_again() {
    let ready = Ready::new("8", "ready = 2");
    ready.on();
    let taken = ready.takes(&["--name", "mine", "--label", "for=me"]);
    assert_eq!(
        (&taken["outcome"], &taken["name"]),
        (&json!("taken"), &json!("mine")),
        "{taken}"
    );
    assert_eq!(
        ready.computer.cloud().starts(),
        2,
        "nothing was started for it"
    );
    let ran = ready.computer.run(&["exec", "mine", "--", "true"]);
    assert!(ran.status.success(), "{ran:?}");
    let ps = ready.computer.result(&["ps"]);
    let mut open = ps["servers"].as_array().expect("a list").iter();
    let its = open.find(|one| one["name"] == "mine").expect("there");
    assert_eq!(
        (&its["project"], &its["labels"]["for"]),
        (&json!("weave"), &json!("me")),
        "{its}"
    );
    assert!(its["started_for"]["given_at"].is_string(), "{its}");
    ready.looks();
    assert_eq!(ready.servers().len(), 3, "one in use and two that wait");
    let pool = ready.pool();
    assert_eq!(
        (&pool["ready"], &pool["in_use"]),
        (&json!(2), &json!(1)),
        "{pool}"
    );
    // Turning it off leaves alone what somebody has.
    let off = ready.computer.run(&["pools", "off", "ci", "--yes"]);
    assert!(off.status.success(), "{off:?}");
    let said = String::from_utf8_lossy(&off.stdout);
    assert!(said.contains("2 servers that wait"), "{said}");
    assert_eq!(ready.servers().len(), 1);
    ready.computer.result(&["down", "mine"]);
    ready.is_over("off");
}

/// Asking again with the same key is the same request.
#[test]
fn a_key_gets_one_server_however_often_it_is_asked() {
    let ready = Ready::new("8", "ready = 2");
    ready.on();
    let all = at_once(4, |_| ready.takes(&["--key", "build-7"])["id"].clone());
    let all: BTreeSet<_> = all.iter().map(Value::to_string).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    ready.off();
    assert_eq!(ready.servers().len(), 1);
}

/// Two get what waits. All others start one of their own or are refused by a cap, and nobody gets the server of another.
#[test]
fn of_twenty_requests_for_two_ready_servers_two_get_them() {
    let ready = Ready::new("8", "ready = 2");
    // The cap has room for the pool and for six more servers.
    let config = Ready::config("8", "ready = 2").replace("day = 40", "day = 12");
    write_config(&ready.computer, &config);
    ready.on();
    let all = at_once(20, |one| {
        let output = ready.up(&["--name", &format!("r{one}")]);
        serde_json::from_slice::<Value>(&output.stdout).expect("an answer")
    });
    let of = |outcome: &str| {
        all.iter()
            .filter(|one| one["result"]["outcome"] == outcome)
            .count()
    };
    assert_eq!(of("taken"), 2, "{all:?}");
    let refused: Vec<_> = all.iter().filter(|one| one["ok"] == false).collect();
    assert_eq!(of("started") + refused.len(), 18, "{all:?}");
    for one in &refused {
        assert_eq!(one["error"]["cause"], "cap-reached", "{one}");
    }
    let ids: BTreeSet<_> = all
        .iter()
        .filter(|one| one["ok"] == true)
        .map(|one| one["result"]["id"].to_string())
        .collect();
    assert_eq!(
        ids.len(),
        20 - refused.len(),
        "each has a server of its own"
    );
    assert_eq!(ready.servers().len(), ids.len(), "and no other one runs");
    let spending = ready.computer.result(&["cost"]);
    assert!(!spending.is_null());
}

/// More time costs more, and somebody has to agree to that.
#[test]
fn more_time_for_a_taken_server_is_an_extension() {
    let ready = Ready::new("8", "ready = 1\nhours = 2");
    ready.on();
    ready.computer.cloud().pass_time(MINUTE * 30);
    let taken = ready.takes(&["--for", "3h", "--name", "long"]);
    let end = taken["proved_end"].as_str().expect("an end");
    assert!(end.starts_with("2026-01-01T03:3"), "{taken}");
    ready.off();
    ready.computer.result(&["down", "long"]);
    ready.is_over("off");
}

/// Its own limit holds for waiting and for working together, and then it starts nothing.
#[test]
fn a_pool_never_spends_more_in_a_day_than_somebody_agreed_to() {
    // One server for two hours costs 0.72.
    let ready = Ready::new("2", "ready = 1\nhours = 2");
    ready.on();
    for one in 0..4 {
        ready.up(&["--name", &format!("r{one}"), "--key", &format!("k{one}")]);
        ready.looks();
    }
    let pool = ready.pool();
    let most = pool["spent"].as_u64().expect("known");
    assert!(most <= 2_000_000, "{pool}");
    let of_the_pool = |one: &&Value| one["started_for"]["what"] == "pool";
    let ps = ready.computer.result(&["ps"]);
    let its = ps["servers"]
        .as_array()
        .expect("a list")
        .iter()
        .filter(of_the_pool)
        .count();
    assert_eq!(its, 2, "{ps}");
    ready.off();
}

/// A server on which nobody can work is no server. It ends, and the next one is given.
#[test]
fn a_waiting_server_that_does_not_answer_is_not_given_out() {
    let ready = Ready::new("8", "ready = 2");
    ready.on();
    let first = &ready.servers()[0];
    ready.computer.cloud().pause(first, true);
    let taken = ready.takes(&["--name", "mine"]);
    assert!(
        ["taken", "started"].contains(&taken["outcome"].as_str().expect("words")),
        "{taken}"
    );
    let ran = ready.computer.run(&["exec", "mine", "--", "true"]);
    assert!(ran.status.success(), "{ran:?}");
    ready.off();
    ready.computer.result(&["down", "mine"]);
}

/// Without a request for a while it rests, and a request wakes it.
#[test]
fn a_pool_that_nobody_asks_rests_and_a_request_wakes_it() {
    let ready = Ready::watched("8", "ready = 1\nhours = 4\nidle = \"1h\"");
    ready.on();
    ready.comes_by_itself("its rest", || {
        ready.computer.cloud().pass_time(MINUTE);
        ready.servers().is_empty()
    });
    ready.comes_by_itself("the reason", || {
        let why = ready.pool()["why"].as_str().unwrap_or_default().to_owned();
        why.contains("Nobody asked for a server")
    });
    let started = ready.takes(&["--name", "mine"]);
    assert_eq!(started["outcome"], "started", "none was ready: {started}");
    ready.comes_by_itself("a new one that waits", || ready.pool()["ready"] == 1);
    ready.off();
    ready.computer.result(&["down", "mine"]);
    ready.is_over("off");
}

#[test]
fn after_three_starts_that_gave_none_it_stops_until_somebody_turns_it_on_again() {
    let ready = Ready::watched("20", "ready = 1\nidle = \"24h\"");
    let cloud = ready.computer.cloud();
    for _ in 0..40 {
        cloud.make_trouble(Operation::Start, Trouble::NoCapacity);
    }
    ready.on();
    ready.comes_by_itself("its third try", || {
        cloud.pass_time(MINUTE);
        ready.pool()["failed"] == 3
    });
    for _ in 0..30 {
        cloud.pass_time(MINUTE * 5);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(40 - cloud.waiting(Operation::Start), 3);
    let said = ready.computer.run(&["pools"]);
    assert!(
        text(&said.stdout).contains("3 starts in a row gave none"),
        "{said:?}"
    );
    cloud.forget_troubles();
    ready.on();
    assert_eq!(ready.pool()["ready"], 1);
    ready.off();
    ready.is_over("off");
}

/// Another number in the file is not what somebody agreed to.
#[test]
fn a_change_in_the_config_needs_a_new_yes() {
    let ready = Ready::watched("20", "ready = 1\nidle = \"24h\"");
    ready.on();
    write_config(
        &ready.computer,
        &Ready::config("30", "ready = 3\nidle = \"24h\""),
    );
    ready.comes_by_itself("the reason", || {
        ready.computer.cloud().pass_time(MINUTE);
        ready.pool()["why"]
            .as_str()
            .unwrap_or_default()
            .contains("It has changed in config.toml")
    });
    ready.has_at_most(1, "without a yes");
    ready.on();
    assert_eq!(ready.servers().len(), 3);
    ready.off();
    ready.is_over("off");
}
