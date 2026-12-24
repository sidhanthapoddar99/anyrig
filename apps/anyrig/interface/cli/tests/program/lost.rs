//! Servers whose record or proof was lost. They stay in sight, and an ID is enough to end one.

use std::fs;

use anyrig_types::cause::Cause;
use serde_json::json;

use crate::computer::{Computer, text, write_config};

fn lose_the_database(computer: &Computer) {
    for name in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let _ = fs::remove_file(computer.home().join(name));
    }
}

#[test]
fn a_server_without_a_record_is_a_problem_until_it_is_ended() {
    let computer = Computer::ready();
    let by_id = computer.up("one", &["--label", "run=7"]);
    let by_name = computer.up("two", &[]);
    lose_the_database(&computer);
    for list in ["ps", "status"] {
        let now = computer.result(&[list]);
        assert_eq!(now["open_servers"], 2, "{list}");
        let problems = now["problems"].as_array().expect("a list");
        assert_eq!(problems.len(), 2);
        // Both started in the same moment, so either can be the first.
        for id in [&by_id, &by_name] {
            let fix = format!("End it by its ID: anyrig down {id}");
            let its = problems.iter().find(|problem| problem["fix"] == fix);
            assert_eq!(its.expect("a problem")["cause"], "record-damaged");
        }
    }
    let listed = computer.run(&["ps"]);
    let said = text(&listed.stdout);
    let line = "Open servers whose records cannot be read, named below: 2.\n";
    assert!(said.starts_with(line), "{said}");
    let up = ["up", "--type", "t3.small", "--yes"];
    for words in [&up[..], &["up", "--type", "t3.small", "--dry-run"]] {
        let error = computer.refused(words, Cause::RecordDamaged);
        let fix = error["fix"].as_str().expect("text");
        assert!(fix.contains(&by_id) || fix.contains(&by_name), "{fix}");
    }
    computer.refused(
        &["extend", "one", "--for", "1h", "--yes"],
        Cause::RecordDamaged,
    );
    // Its labels were in the database, so nobody can say that no server has them.
    let error = computer.refused(&["down", "--label", "run=7", "--yes"], Cause::RecordDamaged);
    let message = error["message"].as_str().expect("text");
    assert!(
        message.contains(&by_id) && message.contains(&by_name),
        "{message}"
    );
    assert_eq!(computer.cloud().left().len(), 2);

    lose_the_database(&computer);
    let gone = computer.result(&["down", &by_id]);
    assert_eq!(
        gone,
        json!({"servers": [{"id": by_id, "name": "one", "outcome": "ended"}]})
    );
    computer.result(&["down", "two"]);
    assert_eq!(computer.cloud().left(), []);
    let now = computer.result(&["status"]);
    assert_eq!(
        (&now["open_servers"], &now["problems"]),
        (&json!(0), &json!([]))
    );
    computer.result(&up);
}

#[test]
fn an_end_by_labels_ends_what_it_can_read_and_says_what_it_cannot() {
    let computer = Computer::ready();
    let lost = computer.up("lost", &["--label", "run=7"]);
    lose_the_database(&computer);
    // A start is refused now, so the other one comes from a home that knows both.
    let proof = computer.home().join("servers").join(format!("{lost}.json"));
    let kept = fs::read(&proof).expect("a proof");
    fs::remove_file(&proof).expect("moved away");
    computer.up("known", &["--label", "run=7"]);
    fs::write(&proof, kept).expect("put back");
    let (code, answer) = computer.json(&["down", "--label", "run=7"]);
    assert_eq!(code, i32::from(Cause::RecordDamaged.exit_code()));
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(
        message.contains("known") && message.contains(&lost),
        "{message}"
    );
    let left = computer.cloud().left();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].tag.as_ref().map(ToString::to_string), Some(lost));
}

#[test]
fn a_database_that_cannot_be_read_keeps_no_server_alive() {
    let computer = Computer::ready();
    let id = computer.up("demo", &[]);
    write_config(&computer, "[caps\n");
    lose_the_database(&computer);
    fs::write(computer.home().join("anyrig.db"), "no database at all").expect("written");
    computer.refused(&["ps"], Cause::Database);
    computer.refused(&["down", "demo", "--yes"], Cause::Database);
    assert_eq!(computer.cloud().left().len(), 1);
    computer.result(&["down", &id]);
    assert_eq!(computer.cloud().left(), []);
}

#[test]
fn a_proof_that_cannot_be_read_is_a_problem_with_its_id() {
    let computer = Computer::ready();
    let id = computer.up("demo", &[]);
    lose_the_database(&computer);
    let proof = computer.home().join("servers").join(format!("{id}.json"));
    fs::write(&proof, "{}").expect("written");
    let now = computer.result(&["ps"]);
    assert_eq!(now["open_servers"], 1);
    assert_eq!(now["problems"][0]["cause"], "not-ours");
    assert!(
        now["problems"][0]["fix"]
            .as_str()
            .expect("text")
            .contains(&id)
    );
    for words in [["down", &id, "--yes"], ["down", "demo", "--yes"]] {
        let (code, answer) = computer.json(&words);
        assert_ne!(code, 0);
        assert!(
            answer["error"]["message"]
                .as_str()
                .expect("text")
                .contains(&id)
        );
    }
}

/// "Gone already" about an old server would hide the open one that nobody can read.
#[test]
fn a_past_server_never_stands_in_for_an_open_one_that_cannot_be_read() {
    let computer = Computer::ready();
    computer.up("demo", &["--label", "run=7"]);
    computer.result(&["down", "demo"]);
    computer.result(&["down", "demo"]);
    let id = computer.up("demo", &["--label", "run=7"]);
    computer.damage(&id);
    for (words, cause) in [
        (&["down", "demo", "--yes"][..], Cause::NotFound),
        (&["extend", "demo", "--for", "1h", "--yes"], Cause::NotFound),
        (&["down", "--label", "run=7", "--yes"], Cause::RecordDamaged),
        (
            &["extend", &id, "--for", "1h", "--yes"],
            Cause::RecordDamaged,
        ),
    ] {
        let error = computer.refused(words, cause);
        let message = error["message"].as_str().expect("text");
        assert!(message.contains(&id), "{words:?}: {message}");
    }
    assert_eq!(computer.cloud().left().len(), 1);
    let listed = computer.result(&["ps"]);
    assert_eq!(
        (&listed["servers"], &listed["open_servers"]),
        (&json!([]), &json!(1))
    );
    assert_eq!(
        computer.result(&["down", &id])["servers"][0]["outcome"],
        "ended"
    );
    assert_eq!(computer.cloud().left(), []);
}
