//! `anyrig cost`: the way out when the record of a past server is damaged. Only a person takes it.

use anyrig_types::cause::Cause;
use serde_json::{Value, json};

use crate::{computer::Computer, pty::Pty};

/// A person at a terminal says what it did cost, and answers the question. Gives the code and the screen.
fn said(computer: &Computer, id: &str, dollars: &str, answer: &str) -> (Option<i32>, String) {
    let mut command = computer.command(&["cost", id, dollars]);
    command.env("USER", "sam");
    let mut pty = Pty::start(&command, (160, 50), true);
    pty.wait_for("Type y for yes: ", 0);
    pty.write(answer);
    let code = pty.ended().code();
    (code, pty.text())
}

/// The same, and it does not come to the question.
fn refused(computer: &Computer, id: &str, dollars: &str) -> String {
    let mut pty = Pty::start(&computer.command(&["cost", id, dollars]), (160, 50), true);
    pty.wait_for("\n", pty.wait_for("To fix it: ", 0));
    assert!(!pty.ended().success(), "{}", pty.text());
    let text = pty.text();
    assert!(!text.contains("Type y"), "{text}");
    text
}

fn unsaid(computer: &Computer) -> Value {
    computer.result(&["cost", "--not-known"])["servers"].take()
}

/// What is left of the cap of $10 for a day, once a server of $0.36 is set aside.
fn left(computer: &Computer) -> Value {
    let planned = computer.result(&["up", "--type", "t3.small", "--for", "1h", "--dry-run"]);
    planned["caps"][0]["left"].clone()
}

/// A server that ran, whose record was damaged before its end.
fn damaged_and_gone(computer: &Computer) -> String {
    let id = computer.up("demo", &["--for", "2h"]);
    computer.damage(&id);
    computer.result(&["down", &id]);
    id
}

#[test]
fn nothing_is_said_about_a_server_that_is_still_open() {
    let computer = Computer::ready();
    let id = computer.up("demo", &["--for", "2h"]);
    assert_eq!(unsaid(&computer), json!([]));
    let end = format!("anyrig down {id}");
    let text = refused(&computer, &id, "1");
    assert!(text.contains(&end), "{text}");
    computer.damage(&id);
    let text = refused(&computer, &id, "1");
    assert!(text.contains(&end), "{text}");
}

/// Its record is closed, and the proof of its server is still there. Only an end that is through removes it.
#[test]
fn nothing_is_said_about_a_server_whose_end_is_not_through() {
    let computer = Computer::ready();
    let id = computer.up("demo", &["--for", "2h"]);
    drop(computer.until("end.closed", &["down", &id, "--yes"]));
    computer.damage(&id);
    let text = refused(&computer, &id, "1");
    assert!(text.contains(&format!("anyrig down {id}")), "{text}");
    computer.result(&["down", &id]);
    assert_eq!(said(&computer, &id, "1", "y\r").0, Some(0));
}

/// An update reads it again, so what somebody says now would only stand in its way.
#[test]
fn what_a_newer_anyrig_wrote_is_not_lost() {
    let computer = Computer::ready();
    let id = computer.up("demo", &["--for", "2h"]);
    computer.result(&["down", &id]);
    computer.database(|its| {
        let newer = "UPDATE records SET body = json_set(body, '$.version', 2) WHERE id = ?1";
        assert_eq!(its.execute(newer, [&id]).expect("changed"), 1);
    });
    assert_eq!(unsaid(&computer)[0]["is_newer"], true);
    let text = refused(&computer, &id, "1");
    assert!(text.contains("anyrig update"), "{text}");
}

#[test]
fn only_a_person_who_answers_with_y_says_what_a_server_did_cost() {
    let computer = Computer::ready();
    let id = damaged_and_gone(&computer);
    let up = ["up", "--type", "t3.small", "--yes"];
    let error = computer.refused(&up, Cause::RecordDamaged);
    let fix = error["fix"].as_str().expect("text");
    assert!(
        fix.contains(&format!("anyrig cost {id} <dollars>")),
        "{fix}"
    );
    assert_eq!(unsaid(&computer)[0]["id"], id);

    computer.refused(&["cost", &id, "1"], Cause::Usage);
    let output = computer.run(&["cost", &id, "1"]);
    assert_eq!(output.status.code(), Some(2));
    let (code, _) = said(&computer, &id, "1", "yes\r");
    assert_eq!(code, Some(i32::from(Cause::Stopped.exit_code())));
    assert_eq!(unsaid(&computer)[0]["said"], json!([]));
    computer.refused(&up, Cause::RecordDamaged);
}

#[test]
fn what_a_person_said_opens_the_caps_again_and_can_only_become_more() {
    let computer = Computer::ready();
    let id = damaged_and_gone(&computer);
    let (code, screen) = said(&computer, &id, "1.5", "y\r");
    assert_eq!(code, Some(0), "{screen}");
    assert_eq!(left(&computer), 10_000_000 - 360_000 - 1_500_000);
    let its = unsaid(&computer)[0]["said"][0].take();
    assert_eq!(
        its,
        json!({"amount": 1_500_000, "by": "sam", "at": "2026-01-01T00:00:00Z"})
    );
    computer.up("again", &["--for", "2h"]);

    let text = refused(&computer, &id, "1.499999");
    assert!(text.contains("sam said $1.50"), "{text}");
    let text = refused(&computer, &id, "1000001");
    assert!(text.contains("more than any server costs"), "{text}");
    said(&computer, &id, "2", "y\r");
    assert_eq!(left(&computer), 10_000_000 - 720_000 - 360_000 - 2_000_000);
    let both = unsaid(&computer)[0]["said"].take();
    assert_eq!(both.as_array().map(Vec::len), Some(2));
    let listed = computer.run(&["cost", "--not-known"]);
    let listed = crate::text(&listed.stdout);
    assert!(
        listed.contains("$2.00, said by sam on 2026-01-01"),
        "{listed}"
    );
}

#[test]
fn a_cost_that_is_known_is_never_changed() {
    let computer = Computer::ready();
    let id = computer.up("demo", &["--for", "2h"]);
    computer.result(&["down", &id]);
    let before = computer.result(&["history"]);
    let text = refused(&computer, &id, "5");
    assert!(text.contains("is known: $0.36"), "{text}");
    let text = refused(&computer, "rec_00000000000000000000000000", "5");
    assert!(text.contains("There is nothing past with the ID"), "{text}");
    assert_eq!(computer.result(&["history"])["servers"], before["servers"]);

    // The server cannot be read, and its reservation still says what it did cost.
    computer.damage(&id);
    let text = refused(&computer, &id, "0.35");
    assert!(text.contains("the other records say $0.36"), "{text}");
    let (code, screen) = said(&computer, &id, "0.36", "y\r");
    assert_eq!(code, Some(0), "{screen}");
    let listed = computer.run(&["cost", "--not-known"]);
    assert!(crate::text(&listed.stdout).contains("$0.36, said by sam"));
}
