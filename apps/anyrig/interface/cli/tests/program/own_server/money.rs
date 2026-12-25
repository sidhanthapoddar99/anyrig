//! An own server has no provider, no end and no part in any limit. What ends, extends, counts or cleans up rented
//! servers passes it by.

use std::{fs, thread, time::Duration};

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use super::{Person, left};
use crate::computer::{Computer, wait};

#[test]
fn whatever_ends_or_starts_a_server_refuses_it() {
    let person = Person::with_a_server();
    let id = person.server("homelab")["id"]
        .as_str()
        .expect("an ID")
        .to_owned();
    let rented = person.up("demo", &["--label", "team=red"]);
    let run = person.loses("echo up; sleep 300");
    for name in ["homelab", &id] {
        let error = person.refused(&["down", name, "--yes"], Cause::Unsupported);
        assert!(
            error["fix"].as_str().expect("text").contains("anyrig stop"),
            "{error}"
        );
        person.refused(
            &["extend", name, "--for", "1h", "--yes"],
            Cause::Unsupported,
        );
    }
    for words in [
        &["up", "--account", "homelab", "--type", "t3.small"][..],
        &[
            "run",
            "--account",
            "homelab",
            "--type",
            "t3.small",
            "--",
            "true",
        ],
        &["types", "--account", "homelab"],
    ] {
        let output = person
            .computer
            .run(&[&words[..1], &["--json"], &words[1..]].concat());
        let answer: Value = serde_json::from_slice(&output.stdout).expect("one answer");
        assert_eq!(
            answer["error"]["cause"], "unsupported",
            "{words:?}: {answer}"
        );
        let fix = answer["error"]["fix"].as_str().expect("text");
        assert!(fix.contains("anyrig exec homelab"), "{answer}");
    }
    // Two rented ones go by their label, and nothing there is asked or ended.
    let taken = person.servers.taken();
    person.up("demo-2", &["--label", "team=red"]);
    person.result(&["down", "--label", "team=red", "--many"]);
    assert_eq!(person.result(&["ps"])["open_servers"], 0);
    assert_eq!((left(&run), person.servers.taken()), (2, taken));
    assert_eq!(person.server("homelab")["open_runs"], 1);
    assert!(person.cloud().starts() == 2 && !rented.is_empty());
}

/// Its cost is the person's own, and stands beside what a provider bills.
#[test]
fn it_counts_in_no_limit_and_a_run_without_an_end_has_no_cost() {
    let person = Person::new();
    let before = person.result(&["status"]);
    person.adds("homelab", 0, &["--cost", "1000"]);
    person.run(&["exec", "homelab", "--", "true"]);
    let lost = person.loses("echo up; sleep 300");
    // Its record is as old as the longest look back at a limit, and a limit of ten dollars is far below it.
    person
        .cloud()
        .pass_time(jiff::SignedDuration::from_hours(5));
    let status = person.result(&["status"]);
    assert_eq!(status["open_servers"], 0);
    assert_eq!(
        status["problems"], before["problems"],
        "nobody has to watch it, and it is past no end"
    );
    let ps = person.run(&["ps"]);
    let ps = String::from_utf8_lossy(&ps.stdout).into_owned();
    assert!(
        ps.contains(&lost) && ps.starts_with("No server is open."),
        "{ps}"
    );
    person.up("demo", &[]);
    person.result(&["down", "demo"]);

    let stopped = person.result(&["stop", &lost]);
    assert_eq!(stopped["runs"][0]["server_had_restarted"], false);
    let lost_again = person.loses("echo up; sleep 300");
    person.servers.restart(0);
    let checked = person.result(&["server", "check"]);
    assert_eq!(checked["problems"], json!([]), "{checked}");
    let its = person.run_called(&lost_again);
    assert_eq!(
        (&its["ended_by"], &its["cost"]),
        (&json!("restart"), &Value::Null),
        "{its}"
    );
    let text = person.run(&["history"]);
    let text = String::from_utf8_lossy(&text.stdout).into_owned();
    let line = text.lines().find(|line| line.contains(&lost_again));
    let line = line.expect("its line");
    // How long it ran, its exit code and what it cost.
    assert_eq!(line.matches("not known").count(), 3, "{text}");
}

/// The service watches rented servers and ends what is past its end. An own one is nothing to watch.
#[test]
fn the_service_leaves_it_alone() {
    let mut computer = Computer::watched();
    computer.lingers = 1;
    let person = Person::on(computer);
    person.adds("homelab", 0, &[]);
    let run = person.loses("echo up; sleep 300");
    let taken = person.servers.taken();
    let rented = person.up("demo", &["--for", "1h"]);
    wait("the service", || {
        (!person.services().is_empty()).then_some(())
    });
    person
        .cloud()
        .pass_time(jiff::SignedDuration::from_hours(48));
    wait("the end of the rented one", || {
        let past = person.result(&["history", "--since", "90d"]);
        let past = past["servers"].as_array().expect("a list").clone();
        past.iter()
            .any(|one| one["id"] == rented.as_str())
            .then_some(())
    });
    // Nothing is left to watch, so it goes, although an own server is there.
    wait("the end of the service", || {
        person.services().is_empty().then_some(())
    });
    thread::sleep(Duration::from_millis(200));
    assert_eq!((left(&run), person.servers.taken()), (2, taken));
    assert_eq!(person.lost(), [run]);
    assert_eq!(person.server("homelab")["open_runs"], 1);
}

#[test]
fn an_uninstall_names_it_and_changes_nothing_there() {
    let person = Person::with_a_server();
    let run = person.loses("echo up; sleep 300");
    let taken = person.servers.taken();
    let gone = person.result(&["uninstall", "--purge"]);
    let own = gone["own_servers"].to_string();
    assert!(own.contains("homelab"), "{gone}");
    let mut kept = super::names(&person.home());
    kept.retain(|name| !name.starts_with("fake-"));
    assert_eq!(kept, [""; 0], "only the stand-in for a cloud is left");
    assert!(person.servers.login().exists());
    assert_eq!((left(&run), person.servers.taken()), (2, taken));
}

/// A rented server and an own one can still get one name. Then a command has to say which one it means, and only the
/// rented one is ever ended.
#[test]
fn a_name_means_one_server() {
    let person = Person::with_a_server();
    let rented = person.up("homelab", &[]);
    person.no_exec(Cause::Usage);
    let ran = person.run(&["exec", &rented, "--", "true"]);
    assert!(ran.status.success(), "{ran:?}");
    let down = person.result(&["down", "homelab"]);
    assert!(down.to_string().contains(&rented), "{down}");
    let ran = person.run(&["exec", "homelab", "--", "true"]);
    assert!(ran.status.success(), "{ran:?}");
    person.refused(&["down", "homelab", "--yes"], Cause::Unsupported);
    person.up("demo", &[]);
    let words = person.words("demo", 1);
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    person.refused(&words, Cause::Usage);
    assert!(
        fs::read_to_string(person.home().join("config.toml"))
            .is_ok_and(|its| !its.contains("servers.demo"))
    );
}
