//! Servers that only their proof still knows about.

use anyrig_base::proof::Proof;

use super::*;

/// A server with its proof, whose record is then lost.
fn lose(rig: &Rig, name: &str) -> RecordId {
    let id = rig.server(name, "2026-12-01T18:00:00Z", "2026-12-01T22:00:00Z", None);
    let home = rig.inventory.home();
    let records = Store::open(home)
        .and_then(|store| store.list(false))
        .expect("read");
    let record = records
        .sound
        .iter()
        .find(|one| one.id == id)
        .expect("written");
    let proof = Proof::before(record, at(NOW)).expect("a server");
    proof.write(home).expect("written");
    for file in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let _ = std::fs::remove_file(home.root().join(file));
    }
    id
}

#[test]
fn a_server_without_a_record_is_a_problem_and_counts_as_open() {
    let rig = Rig::new(CONFIG);
    let id = lose(&rig, "build");
    let snapshot = rig.read();
    assert_eq!((snapshot.servers.len(), snapshot.open_servers), (0, 1));
    let account = snapshot.accounts.iter().find(|one| one.name == "main");
    assert_eq!(account.expect("the account").open_servers, 1);
    assert_eq!(snapshot.problems.len(), 1);
    let Refusal {
        cause,
        message,
        fix,
    } = &snapshot.problems[0].refusal;
    assert_eq!(*cause, Cause::RecordDamaged);
    assert!(message.contains("Its name is build"), "{message}");
    assert_eq!(*fix, format!("End it by its ID: anyrig down {id}"));
    // Nobody can tell what it costs, so no sum claims to be whole and nothing says what is left.
    let spending = &snapshot.spending;
    assert!(spending.at_least && spending.open_at_least);
    for limit in &snapshot.limits {
        assert!(limit.at_least, "{limit:?}");
        assert_eq!(limit.left, None, "{limit:?}");
    }
}

#[test]
fn a_proof_that_cannot_be_read_counts_too_and_names_the_id() {
    let rig = Rig::new(CONFIG);
    let id = lose(&rig, "build");
    let path = rig.inventory.home().proof(&id);
    files::write_private(&path, b"{}").expect("written");
    let snapshot = rig.read();
    assert_eq!(snapshot.open_servers, 1);
    let Refusal {
        cause,
        message,
        fix,
    } = &snapshot.problems[0].refusal;
    assert_eq!(*cause, Cause::NotOurs);
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(fix.contains(id.as_str()), "{fix}");
}

#[test]
fn a_server_with_its_record_and_its_proof_is_one_server_and_no_problem() {
    let rig = Rig::new(CONFIG);
    let id = rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let home = rig.inventory.home();
    // Also when nobody can read the proof, because the record says all that the screens show.
    files::write_private(&home.proof(&id), b"{}").expect("written");
    let snapshot = rig.read();
    assert_eq!((snapshot.open_servers, snapshot.problems.len()), (1, 0));
    // A record that is damaged is a problem of its own, and the server is not counted twice.
    rig.damage(&id, "body = 'nothing'");
    let snapshot = rig.read();
    assert_eq!((snapshot.open_servers, snapshot.problems.len()), (1, 1));
}
