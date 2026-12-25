//! Nothing is ended or changed without the proof that this computer started it, and the proof alone is
//! enough to end it.

use std::os::unix::fs::PermissionsExt;

use anyrig_base::files;
use anyrig_fake::REGION;
use anyrig_lifecycle::Outcome;
use anyrig_provider_contract::Provider;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    server::ServerState,
};
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::{
    crashes::at,
    rig::{HOURS, Rig, request},
};

fn proof(rig: &Rig, id: &RecordId) -> Value {
    let text = std::fs::read(rig.home.proof(id)).expect("a proof");
    serde_json::from_slice(&text).expect("JSON")
}

fn write(rig: &Rig, id: &RecordId, text: impl AsRef<[u8]>) {
    files::write_private(&rig.home.proof(id), text.as_ref()).expect("written");
}

fn change(rig: &Rig, id: &RecordId, change: impl FnOnce(&mut Value)) {
    let mut now = proof(rig, id);
    change(&mut now);
    write(rig, id, now.to_string());
}

fn provider_id(rig: &Rig, id: &RecordId) -> String {
    rig.server(id).provider_id.expect("an ID")
}

/// Loses the database, as a broken disk or a wrong `rm` would, and opens the home again.
fn lose_the_database(rig: &Rig) -> Rig {
    for ending in ["", "-wal", "-shm"] {
        let mut path = rig.home.database().into_os_string();
        path.push(ending);
        let _ = std::fs::remove_file(path);
    }
    let rig = Rig::at(rig.home.root());
    assert_eq!(rig.records(), []);
    rig
}

fn only_unsettled(outcomes: Vec<Outcome>) -> Refusal {
    match outcomes.as_slice() {
        [Outcome::Unsettled(refusal)] => refusal.clone(),
        _ => panic!("{outcomes:?}"),
    }
}

/// The end, the extension and the recovery all leave this server alone, and say where it is.
async fn assert_untouched(rig: &Rig, id: &RecordId, what: &str) {
    let (left, disks, records) = (rig.fake.left(), rig.fake.disks(), rig.records());
    let end = rig.life().end(id).await.expect_err("no end");
    let extend = rig.life().extend(id, rig.end_time(HOURS + 1)).await;
    let recover = only_unsettled(rig.recover().await);
    for refusal in [end, extend.expect_err("no extension"), recover] {
        assert_eq!(refusal.cause, Cause::NotOurs, "{what}: {refusal:?}");
        assert!(refusal.message.contains(id.as_str()), "{what}: {refusal:?}");
        assert!(refusal.fix.contains("console"), "{what}: {refusal:?}");
        assert!(
            refusal.fix.contains("fake, account "),
            "{what}: {refusal:?}"
        );
    }
    assert_eq!(rig.fake.left(), left, "{what}");
    assert_eq!(rig.fake.disks(), disks, "{what}");
    assert_eq!(rig.records(), records, "{what}");
}

#[tokio::test]
async fn the_proof_is_there_before_the_provider_is_asked_and_goes_last() {
    let rig = Rig::new();
    at(&rig, "starts", "start.proof-written").kill();
    assert_eq!(rig.fake.starts(), 0, "nobody was asked yet");
    let id = rig.only_server();
    let before = proof(&rig, &id);
    assert_eq!(before["server"], id.as_str());
    assert_eq!(before["provider"], "fake");
    assert_eq!(before["account_id"], "account-1");
    assert_eq!(before["region"], REGION);
    assert_eq!(before["name"], "trial");
    assert_eq!(before["made"], Value::Null);
    let meta = std::fs::metadata(rig.home.proof(&id)).expect("a file");
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);

    let rig = Rig::new();
    at(&rig, "starts", "start.id-written").kill();
    let id = rig.only_server();
    assert_eq!(rig.server(&id).provider_id, None, "the proof has it first");
    let made = &proof(&rig, &id)["made"];
    assert_eq!(made["id"], rig.fake.left()[0].id);
    assert_eq!(made["parts"], json!(rig.fake.disks()));
    assert_eq!(rig.recover().await, [Outcome::Ended]);

    let rig = Rig::new();
    let id = rig.start(&request()).await;
    at(&rig, "ends", "end.gone").kill();
    assert!(rig.home.proof(&id).exists(), "the record is still open");
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn without_a_proof_a_server_is_left_alone_until_it_is_gone() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let kept = std::fs::read(rig.home.proof(&id)).expect("a proof");
    std::fs::remove_file(rig.home.proof(&id)).expect("removed");
    assert_untouched(&rig, &id, "no proof").await;
    write(&rig, &id, "{");
    assert_untouched(&rig, &id, "half a proof").await;
    write(&rig, &id, &kept);
    change(&rig, &id, |proof| proof["version"] = json!(2));
    assert_untouched(&rig, &id, "a proof of another version").await;
    // The record knows the exact ID, so it can close once the provider says that this one is gone.
    rig.fake.end_in_console(&provider_id(&rig, &id));
    rig.life().end(&id).await.expect("gone");
    rig.assert_settled();
}

#[tokio::test]
async fn a_proof_that_names_another_server_ends_neither() {
    let rig = Rig::new();
    let (id, other) = (rig.start(&request()).await, rig.start(&request()).await);
    let kept = proof(&rig, &id);
    let theirs = proof(&rig, &other)["made"].clone();
    rig.life().end(&other).await.expect("ended");
    for (field, value) in [
        ("made", theirs),
        ("made", Value::Null),
        ("account_id", json!("account-2")),
        ("provider", json!("another")),
        ("region", json!("mars-1")),
    ] {
        change(&rig, &id, |proof| proof[field] = value.clone());
        let what = format!("{field} is {value}");
        let refusal = rig.life().end(&id).await.expect_err("no end");
        assert_eq!(refusal.cause, Cause::NotOurs, "{what}");
        let extend = rig.life().extend(&id, rig.end_time(HOURS + 1)).await;
        assert_eq!(extend.expect_err("no").cause, Cause::NotOurs, "{what}");
        let refusal = only_unsettled(rig.recover().await);
        assert_eq!(refusal.cause, Cause::NotOurs, "{what}");
        assert_eq!(rig.fake.left().len(), 1, "{what}");
        // Not even a record is closed: which of the two is gone nobody knows.
        assert_eq!(rig.server(&id).state, ServerState::Proved, "{what}");
        change(&rig, &id, |proof| *proof = kept.clone());
    }
    // A proof under the name of another server is none.
    let text = kept.to_string().replace(id.as_str(), other.as_str());
    write(&rig, &id, text);
    assert_untouched(&rig, &id, "the proof of another").await;
    change(&rig, &id, |proof| *proof = kept);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_replacement_and_a_copy_are_never_extended() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let copy = rig.fake.copy_tag(&provider_id(&rig, &id));
    let end = rig.end_time(HOURS + 1);
    rig.life().extend(&id, end).await.expect("ours, by its ID");
    assert_eq!(rig.fake.end_of(&copy), None, "the copy has no end");
    let other = rig.fake.replace(&provider_id(&rig, &id));
    let refusal = rig.life().extend(&id, rig.end_time(HOURS + 2)).await;
    assert_eq!(refusal.expect_err("ours is gone").cause, Cause::NotFound);
    assert_eq!(rig.fake.end_of(&other), None, "nor has the replacement");
    assert_eq!(rig.recover().await, [Outcome::WentEarly]);
    assert_eq!(rig.fake.disks().len(), 2, "both are still there");
}

/// The answer to the start was lost, so only the tag is left to find ours by, and it was copied with the
/// pending mark.
#[tokio::test]
async fn a_copy_is_not_taken_for_a_server_that_was_never_seen() {
    let rig = Rig::new();
    at(&rig, "starts", "start.asked").kill();
    let (id, ours) = (rig.only_server(), rig.fake.left()[0].id.clone());
    rig.fake.copy_tag(&ours);
    let refusal = only_unsettled(rig.recover().await);
    assert_eq!(refusal.cause, Cause::NotOurs, "two have the tag");
    assert_eq!(rig.fake.disks().len(), 2);
    rig.life().end(&id).await.expect_err("which one is ours?");
    rig.fake.end_in_console(&ours);

    let rig = Rig::new();
    at(&rig, "starts", "start.asked").kill();
    let (id, ours) = (rig.only_server(), rig.fake.left()[0].id.clone());
    rig.fake.pass_time(SignedDuration::from_mins(30));
    rig.fake.replace(&ours);
    let refusal = only_unsettled(rig.recover().await);
    assert_eq!(refusal.cause, Cause::NotOurs, "it started much later");
    let refusal = rig.life().end(&id).await.expect_err("not ours");
    assert_eq!(refusal.cause, Cause::NotOurs);
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
    only_unsettled(rig.recover().await);
    assert_eq!(rig.fake.disks().len(), 1, "it still runs");
}

/// Only the pending mark tells these two apart: it started at the same moment, and ours is gone.
#[tokio::test]
async fn a_server_in_use_is_not_taken_for_one_that_was_never_seen() {
    let rig = Rig::new();
    at(&rig, "starts", "start.asked").kill();
    let (id, ours) = (rig.only_server(), rig.fake.left()[0].id.clone());
    rig.fake.mark_proved(&ours).await.expect("marked");
    rig.fake.replace(&ours);
    assert_eq!(only_unsettled(rig.recover().await).cause, Cause::NotOurs);
    let refusal = rig.life().end(&id).await.expect_err("not ours");
    assert_eq!(refusal.cause, Cause::NotOurs);
    assert_eq!(rig.fake.disks().len(), 1, "it still runs");
}

#[tokio::test]
async fn a_server_that_lost_its_tag_is_left_alone() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let ours = provider_id(&rig, &id);
    rig.fake.take_tag(&ours);
    let end = rig.life().end(&id).await.expect_err("no end");
    let extend = rig.life().extend(&id, rig.end_time(HOURS + 1)).await;
    for refusal in [end, extend.expect_err("no extension")] {
        assert_eq!(refusal.cause, Cause::NotOurs);
        assert!(refusal.fix.contains(&ours), "{refusal:?}");
    }
    assert_eq!(rig.fake.left()[0].end, Some(rig.end_time(HOURS)));
    // The provider still says when exactly this one is gone.
    rig.fake.end_in_console(&ours);
    rig.life().end(&id).await.expect("gone");
    rig.assert_settled();
}

#[tokio::test]
async fn with_the_database_gone_a_server_is_found_and_ended_by_its_id() {
    for step in [
        "start.proof-written",
        "start.asked",
        "start.id-written",
        "start.proved",
    ] {
        let first = Rig::new();
        at(&first, "starts", step).kill();
        let id = first.only_server();
        let rig = lose_the_database(&first);
        // It may be in use, so the recovery only names it.
        let refusal = only_unsettled(rig.recover().await);
        assert!(refusal.fix.contains(id.as_str()), "{step}: {refusal:?}");
        // Nobody can tell what it costs, so nothing new starts.
        let refusal = rig.life().start(&request()).await.expect_err("no start");
        assert_eq!(refusal.cause, Cause::RecordDamaged, "{step}");
        assert!(refusal.message.contains(id.as_str()), "{step}: {refusal:?}");
        let running = usize::from(step != "start.proof-written");
        assert_eq!(rig.fake.left().len(), running, "{step}");
        if running == 0 {
            // It was never asked for, but nobody can know that until its time is over.
            let refusal = rig.life().end(&id).await.expect_err("not seen");
            assert_eq!(refusal.cause, Cause::CannotTell);
            rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
        }
        rig.life().end(&id).await.expect(step);
        rig.assert_settled();
        let id = rig.start(&request()).await;
        rig.life().end(&id).await.expect("ended");
    }
}

#[tokio::test]
async fn with_the_database_gone_a_server_that_ended_by_itself_is_forgotten() {
    let first = Rig::new();
    let id = first.start(&request()).await;
    let rig = lose_the_database(&first);
    rig.fake.switch_account("account-2");
    let refusal = only_unsettled(rig.recover().await);
    assert_eq!(
        refusal.cause,
        Cause::NotOurs,
        "an empty list from there means nothing"
    );
    let refusal = rig.life().end(&id).await.expect_err("another account");
    assert_eq!(refusal.cause, Cause::NotOurs);
    rig.fake.switch_account("account-1");
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    assert_eq!(rig.recover().await, []);
    assert_eq!(rig.home.proofs().expect("read"), []);
}

#[tokio::test]
async fn with_the_database_gone_a_replacement_is_not_ended_either() {
    let first = Rig::new();
    let id = first.start(&request()).await;
    let other = first.fake.replace(&provider_id(&first, &id));
    let rig = lose_the_database(&first);
    rig.life().end(&id).await.expect("ours is gone");
    assert_eq!(rig.fake.disks().len(), 1, "{other} still runs");
    assert!(!rig.home.proof(&id).exists());
}

#[tokio::test]
async fn a_proof_that_cannot_be_read_is_named_when_the_database_is_gone() {
    let first = Rig::new();
    let id = first.start(&request()).await;
    write(&first, &id, "{");
    let ours = provider_id(&first, &id);
    let rig = lose_the_database(&first);
    let end = rig.life().end(&id).await.expect_err("no end");
    for refusal in [end, only_unsettled(rig.recover().await)] {
        assert_eq!(refusal.cause, Cause::NotOurs);
        assert!(refusal.fix.contains(id.as_str()), "{refusal:?}");
    }
    rig.life().start(&request()).await.expect_err("no start");
    rig.fake.end_in_console(&ours);
}

#[tokio::test]
async fn a_damaged_record_is_ended_by_its_proof_and_by_nothing_else() {
    for with_id in [true, false] {
        let rig = Rig::new();
        at(
            &rig,
            "starts",
            if with_id {
                "start.proved"
            } else {
                "start.asked"
            },
        )
        .kill();
        let id = rig.only_server();
        let database = rusqlite::Connection::open(rig.home.database()).expect("it opens");
        let damage = "UPDATE records SET body = '{}' WHERE id = ?1";
        database.execute(damage, [id.as_str()]).expect("damaged");
        let kept = std::fs::read(rig.home.proof(&id)).expect("a proof");
        std::fs::remove_file(rig.home.proof(&id)).expect("removed");
        let refusal = rig.life().end(&id).await.expect_err("no proof");
        assert_eq!(refusal.cause, Cause::NotOurs);
        assert_eq!(rig.fake.left().len(), 1);
        write(&rig, &id, &kept);
        change(&rig, &id, |proof| proof["account_id"] = json!("account-2"));
        rig.fake.switch_account("account-2");
        let refusal = rig.life().end(&id).await.expect_err("another account");
        assert_eq!(refusal.cause, Cause::NotOurs);
        rig.fake.switch_account("account-1");
        write(&rig, &id, &kept);
        rig.life().end(&id).await.expect("ended");
        assert_eq!((rig.fake.left(), rig.fake.disks()), (vec![], vec![]));
        assert!(!rig.home.proof(&id).exists());
        rig.life().end(&id).await.expect("ending it again succeeds");
    }
}
