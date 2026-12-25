//! The program is killed at each of its steps, and the same command again does what is left.

use std::fs;

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use super::{Person, kill, left, names, write};

impl Person {
    /// Runs it until this step, kills it there, and runs it again.
    fn twice(&self, step: &str, words: &[&str]) -> Value {
        let words = [words, &["--json"]].concat();
        kill(&mut self.until(step, &words).process);
        self.result(&words[..words.len() - 1])
    }

    fn count(&self) -> usize {
        let list = self.result(&["server", "list"]);
        list["servers"].as_array().expect("a list").len()
    }

    /// The folders with the way to a server.
    fn keys(&self) -> usize {
        names(&self.home().join("keys")).len()
    }
}

#[test]
fn an_add_goes_on_where_it_stopped() {
    for step in ["own.looked", "own.recorded"] {
        let person = Person::new();
        let words = person.words("homelab", 0);
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let owned = person.twice(step, &words);
        assert_eq!(owned["servers"][0]["state"], "reachable", "{step}: {owned}");
        assert_eq!(person.count(), 1, "{step}");
        assert!(
            person
                .run(&["exec", "homelab", "--", "true"])
                .status
                .success()
        );
        assert_eq!(person.config().matches("[servers.homelab]").count(), 1);
    }
    // Everything is written by then, so the same name is taken, and confirming it is what is left.
    let person = Person::new();
    let words = person.words("homelab", 0);
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    kill(
        &mut person
            .until("own.entered", &[&words[..], &["--json"]].concat())
            .process,
    );
    let error = person.refused(&words, Cause::Usage);
    let fix = error["fix"].as_str().expect("text");
    assert!(fix.contains("anyrig server confirm homelab"), "{error}");
    let owned = person.result(&["server", "confirm", "homelab"]);
    assert_eq!(owned["servers"][0]["state"], "reachable", "{owned}");
    assert_eq!((person.count(), person.keys()), (1, 1));
}

/// The entry was written by hand, and later the server got another key.
#[test]
fn a_confirm_goes_on_where_it_stopped() {
    for step in ["own.looked", "own.recorded"] {
        let person = Person::new();
        let text = format!(
            "{}\n[servers.homelab]\nssh = \"{}\"\nkey = \"{}\"\n",
            person.config(),
            person.servers.ssh(0),
            person.servers.login().display()
        );
        crate::computer::write_config(&person, &text);
        person.no_exec(Cause::NotConfirmed);
        for round in 0..2 {
            let key = person.servers.fingerprint(0);
            person.refused(
                &["server", "confirm", "homelab", "--host-key", "SHA256:x"],
                Cause::HostKey,
            );
            let words = ["server", "confirm", "homelab", "--host-key", &key];
            let owned = person.twice(step, &words);
            assert_eq!(
                owned["servers"][0]["host_key_fingerprint"], key,
                "{step} {round}"
            );
            assert_eq!(
                person.config(),
                text,
                "a confirm writes nothing into the file"
            );
            assert!(
                person
                    .run(&["exec", "homelab", "--", "true"])
                    .status
                    .success()
            );
            assert_eq!(person.count(), 1);
            person.servers.give_host_key(0, "ed25519");
            person.servers.cut();
        }
    }
}

#[test]
fn a_stop_goes_on_where_it_stopped() {
    let person = Person::with_a_server();
    for step in ["own.run.asked", "own.run.answered"] {
        let other = person.loses("echo up; sleep 300");
        let run = person.loses("echo up; sleep 300");
        assert_ne!(run, other);
        let words = ["stop", &run, "--json"];
        kill(&mut person.until(step, &words).process);
        // Nobody may say that it has ended before the server was asked.
        assert_eq!(person.run_called(&run)["ended_at"], Value::Null, "{step}");
        person.result(&["stop", &run]);
        let its = person.run_called(&run);
        assert!(
            its["ended_at"].is_string() && its["exit_code"].is_null(),
            "{its}"
        );
        assert_eq!((left(&run), left(&other)), (0, 2), "{step}");
        person.result(&["stop", "--all-on", "homelab"]);
        assert_eq!((left(&other), person.lost()), (0, vec![]));
    }
}

#[test]
fn a_clean_goes_on_where_it_stopped() {
    let person = Person::with_a_server();
    write(&person.work().join("app/a"), "one");
    for step in ["own.clean.turn", "own.clean.done"] {
        person.result(&["push", "homelab", "app"]);
        write(&person.there("mine/file"), "a person's own");
        person.sees_its_own();
        let words = ["clean", "homelab", "app", "--json"];
        kill(&mut person.until(step, &words).process);
        assert_eq!(person.there("app").exists(), step == "own.clean.turn");
        person.sees_its_own();
        let gone = person.result(&["clean", "homelab"]);
        let all = gone["folders"].as_array().expect("a list").iter();
        let its = |name: &str| all.clone().find(|one| one["name"] == name).expect("listed");
        assert_eq!(
            (&its("app")["goes"], &its("mine")["goes"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(names(&person.there("")), ["mine"]);
        // A command begins where nothing was ever pushed, and does not look for the folder.
        let ran = person.run(&["exec", "homelab", "--", "pwd"]);
        assert!(ran.status.success(), "{step}: {ran:?}");
    }
}

#[test]
fn a_forget_goes_on_where_it_stopped() {
    for step in ["own.forget.entry", "own.forget.folder", "own.forget.record"] {
        let person = Person::with_a_server();
        let id = person.server("homelab")["id"]
            .as_str()
            .expect("an ID")
            .to_owned();
        person.adds("other", 1, &[]);
        write(&person.work().join("app/a"), "one");
        person.result(&["push", "homelab", "app"]);
        let words = ["server", "forget", "homelab", "--json"];
        kill(&mut person.until(step, &words).process);
        if step == "own.forget.record" {
            person.refused(&["server", "forget", "homelab", "--yes"], Cause::NotFound);
        } else {
            person.result(&["server", "forget", "homelab"]);
        }
        assert_eq!((person.count(), person.keys()), (1, 1), "{step}");
        assert!(
            !person.config().contains("homelab") && person.config().contains("[servers.other]")
        );
        assert!(!person.home().join("keys").join(&id).exists());
        assert!(
            fs::read_to_string(person.there("app/a")).is_ok(),
            "nothing changes there"
        );
        assert!(
            person
                .run(&["exec", "other", "--", "true"])
                .status
                .success()
        );
        // It is another server from now on.
        assert_ne!(person.adds("homelab", 0, &[])["id"], id, "{step}");
    }
}
