//! What an uninstall takes away and what it leaves, and that it never hides a server that still runs.

use std::fs;

use anyrig_types::cause::Cause;
use serde_json::json;

use crate::computer::Computer;

#[test]
fn an_uninstall_keeps_the_home_and_refuses_while_a_server_runs() {
    let computer = Computer::new();
    let id = computer.open_server();
    for words in [&["uninstall"][..], &["uninstall", "--purge"]] {
        let error = computer.refused(words, Cause::ServersRunning);
        assert!(error["message"].as_str().expect("text").contains(&id));
    }
    assert!(computer.program.exists());
    computer.database(|database| {
        database
            .execute("UPDATE records SET open = 0", [])
            .expect("closed");
    });
    let program = fs::canonicalize(&computer.program).expect("it is there");
    let gone = computer.result(&["uninstall"]);
    assert_eq!(
        gone,
        json!({"program": program, "kept": [computer.home()], "own_servers": []})
    );
    assert!(!computer.program.exists());
    assert!(computer.home().join("anyrig.db").exists());
}

#[test]
fn an_uninstall_finds_a_server_by_its_proof_when_the_database_is_gone() {
    let computer = Computer::new();
    let id = computer.open_server();
    let proof = computer.home().join("servers").join(format!("{id}.json"));
    fs::write(&proof, "{}").expect("written");
    for name in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let _ = fs::remove_file(computer.home().join(name));
    }
    for words in [&["uninstall"][..], &["uninstall", "--purge"]] {
        let error = computer.refused(words, Cause::ServersRunning);
        assert!(error["message"].as_str().expect("text").contains(&id));
        assert!(computer.program.exists() && proof.exists());
    }
}

#[test]
fn a_purge_takes_the_home_too_and_a_missing_home_is_not_made() {
    let computer = Computer::new();
    computer.result(&["status"]);
    assert_eq!(
        computer.result(&["uninstall", "--purge"])["kept"],
        json!([])
    );
    assert!(!computer.home().exists());

    let computer = Computer::new();
    computer.result(&["uninstall"]);
    assert!(!computer.home().exists());
}
