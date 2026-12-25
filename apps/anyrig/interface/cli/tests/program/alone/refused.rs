//! What a job cannot do is said before anybody pays for a server.

use anyrig_fake::Market;
use anyrig_types::cause::Cause;

use super::{Alone, START};

#[test]
fn what_cannot_work_is_refused_before_a_server_costs_anything() {
    let alone = Alone::new();
    let refused = |more: &[&str], cause: Cause| {
        let words = [&START[..], more, &["--", "train"]].concat();
        // The same words with --json in front of the two dashes.
        let json = [&START[..], more, &["--json", "--", "train"]].concat();
        let (code, answer) = alone.computer.json_of(&json);
        assert_eq!(code, i32::from(cause.exit_code()), "{more:?}: {answer}");
        assert_eq!(answer["error"]["cause"], cause.name(), "{more:?}");
        assert_eq!(alone.computer.run(&words).status.code(), Some(code));
        answer["error"]["message"]
            .as_str()
            .expect("text")
            .to_owned()
    };
    refused(&["--save", "../out"], Cause::Usage);
    refused(&["--save", ".env"], Cause::Usage);
    refused(&["--save", "work", "--save-every", "10s"], Cause::Usage);
    refused(&["--save", "work", "--save-to", "nowhere"], Cause::NotFound);
    refused(&["--results-to", "nowhere"], Cause::NotFound);
    refused(&["--within", "12h"], Cause::Usage);
    refused(
        &["--within", "1h", "--for", "3h", "--max-usd", "4"],
        Cause::Usage,
    );
    refused(&["--push", "nothing"], Cause::Usage);
    refused(&["--key", "k"], Cause::Usage);
    std::fs::write(alone.computer.work().join("work"), "mine").expect("written");
    refused(&["--pull", "work"], Cause::InTheWay);

    // A bucket for files has no rule that deletes what a job leaves there.
    alone.computer.result(&["bucket", "make", "plain"]);
    let message = refused(&["--results-to", "plain"], Cause::Usage);
    assert!(message.contains("plain"), "{message}");
    assert_eq!(alone.computer.cloud().starts(), 0);
}

/// Nothing that no server can take is found out only once one runs.
#[test]
fn a_command_that_is_too_long_starts_no_server() {
    let alone = Alone::new();
    let long = "x".repeat(121 * 1024);
    let words = Alone::words(&[], &long);
    let (code, answer) = alone.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::Usage.exit_code()), "{answer}");
    assert_eq!(alone.computer.cloud().starts(), 0);
}

/// Beside the job, a server that was rented for it alone is of no use to anybody.
#[test]
fn a_server_on_which_it_never_began_is_ended_at_once() {
    let alone = Alone::new();
    let words = Alone::words(&["--cwd", "/nowhere/at/all"], "exit 0");
    let (code, answer) = alone.computer.json_of(&words);
    assert_ne!(code, 0, "{answer}");
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(message.contains("Its server is ended"), "{message}");
    alone.is_over();
    let job = alone.show(&alone.only());
    assert_eq!(job["job"]["state"], "lost", "{job}");
}

/// A machine without ssh ends once nobody is in contact with it. So a job would end with the terminal, and the person
/// hears what to use instead.
#[test]
fn a_machine_that_lives_by_its_contact_takes_no_job() {
    let alone = Alone::new();
    let _machines = alone.computer.cloud().work_over_a_link();
    let (code, answer) = alone.computer.json_of(&Alone::words(&[], "true"));
    assert_eq!(code, i32::from(Cause::Unsupported.exit_code()), "{answer}");
    let error = &answer["error"];
    let message = error["message"].as_str().expect("text");
    assert!(message.contains("when nobody is in contact"), "{message}");
    let fix = error["fix"].as_str().expect("text");
    assert!(fix.contains("anyrig exec, or anyrig run"), "{fix}");
    assert_eq!(alone.computer.cloud().starts(), 0);

    // The same on one that runs already.
    alone.computer.up("mine", &["--for", "1h"]);
    let words = ["exec", "mine", "--background", "--json", "--", "true"];
    let (code, answer) = alone.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::Unsupported.exit_code()), "{answer}");
    assert_eq!(
        alone.computer.result(&["jobs", "--all"])["jobs"],
        serde_json::json!([])
    );
    alone.computer.result(&["down", "mine"]);
}

/// Such a market only pauses what it takes back, and then the disk bills on. Without the service nobody would end it.
#[test]
fn a_spot_server_that_would_only_stand_still_needs_the_service() {
    let alone = Alone::new();
    alone.computer.cloud().be_a_market(Market::default());
    for words in [
        Alone::words(&["--capacity", "spot"], "true"),
        [
            &["up", "--type", "t3.small", "--yes", "--json"][..],
            &["--capacity", "spot"],
        ]
        .concat(),
    ] {
        let (code, answer) = alone.computer.json_of(&words);
        assert_eq!(code, i32::from(Cause::Unsupported.exit_code()), "{answer}");
        let fix = answer["error"]["fix"].as_str().expect("text");
        assert!(fix.contains("anyrig service start"), "{fix}");
    }
    assert_eq!(alone.computer.cloud().starts(), 0);
}
