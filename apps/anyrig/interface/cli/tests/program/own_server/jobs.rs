//! A background job on one of the person's own servers. It has no end and no spot, so nothing ends it and nothing takes
//! its place.

use super::*;

/// Leaves a command there that says `up` and goes on until the file is there, and gives the job's ID.
fn leaves(person: &Person, more: &[&str]) -> String {
    let go = person.dir.path().join("go");
    let script = format!(
        "echo up; while [ ! -e '{}' ]; do sleep 0.02; done; exit 4",
        go.display()
    );
    let words = [
        &["exec", "homelab", "--background", "--json"],
        more,
        &["--", "sh", "-c", &script],
    ];
    let left = person.result_of(&words.concat());
    left["job"]["job"]["id"].as_str().expect("an ID").to_owned()
}

fn state(person: &Person, id: &str) -> Value {
    person.result(&["jobs", "show", id])["job"].take()
}

#[test]
fn a_job_goes_on_there_and_gives_its_own_code() {
    let person = Person::with_a_server();
    let id = leaves(&person, &[]);
    wait("its first line", || {
        (state(&person, &id)["last_line"] == "up").then_some(())
    });
    fs::write(person.dir.path().join("go"), "").expect("written");
    let (code, ended) = person.json_of(&["jobs", "wait", &id, "--json"]);
    assert_eq!(code, 4, "{ended}");
    // The server is still theirs.
    let list = person.result(&["server", "list"]);
    assert_eq!(list["servers"][0]["name"], "homelab");
}

/// A network that is down ends no job, and there is no provider that could say more.
#[test]
fn a_server_that_does_not_answer_ends_no_job() {
    let person = Person::with_a_server();
    let id = leaves(&person, &[]);
    person.servers.shut(0);
    let shown = state(&person, &id);
    assert_eq!(shown["state"], "running", "{shown}");
    assert_ne!(shown["problem"], Value::Null, "{shown}");
    person.servers.open_again(0);
    let shown = state(&person, &id);
    assert_eq!(
        (&shown["state"], &shown["problem"]),
        (&json!("running"), &Value::Null)
    );
    let stopped = person.result(&["jobs", "stop", &id]);
    assert_eq!(stopped["job"]["state"], "stopped", "{stopped}");
}

#[test]
fn nothing_there_can_be_ended_by_a_job() {
    let person = Person::with_a_server();
    let words = [
        "exec",
        "homelab",
        "--background",
        "--json",
        "--end",
        "--",
        "true",
    ];
    let (code, answer) = person.json_of(&words);
    assert_eq!(code, i32::from(Cause::Unsupported.exit_code()), "{answer}");
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(message.contains("your own server"), "{message}");
    assert_eq!(person.result(&["jobs", "--all"])["jobs"], json!([]));
}
