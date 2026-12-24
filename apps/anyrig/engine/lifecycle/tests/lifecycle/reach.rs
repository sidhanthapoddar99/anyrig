//! A start gives back only a server on which ssh works, and a key lives exactly as long as its server.

use std::{fs, os::unix::fs::PermissionsExt, sync::Mutex, time::Duration};

use anyrig_access::{LIMITS, Limits};
use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Lifecycle, Outcome, Progress, Stop};
use anyrig_types::{cause::Cause, id::RecordId, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{Rig, request};

/// Short, so that a server that never answers is given up within a test.
const SHORT: Limits = Limits {
    boot: SignedDuration::from_secs(1),
    pause: SignedDuration::from_millis(100),
    connect: Duration::from_secs(1),
    ..LIMITS
};

fn mode(path: &std::path::Path) -> u32 {
    let its = fs::metadata(path).expect("it is there");
    its.permissions().mode() & 0o777
}

/// The names of what is in the folder with a server's keys.
fn names(rig: &Rig, id: &RecordId) -> Vec<String> {
    let all = fs::read_dir(rig.home.keys(id)).expect("its folder");
    let name = |one: fs::DirEntry| one.file_name().to_string_lossy().into_owned();
    all.map(|one| name(one.expect("read"))).collect()
}

#[tokio::test]
async fn a_server_gets_keys_of_its_own_and_they_go_with_it() {
    let rig = Rig::new();
    let (one, other) = (rig.start(&request()).await, rig.start(&request()).await);
    let key = |id| fs::read(rig.home.keys(id).join("key")).expect("a key");
    assert_ne!(key(&one), key(&other));
    for id in [&one, &other] {
        assert_eq!(mode(&rig.home.keys(id)), 0o700);
        for name in names(&rig, id) {
            assert_eq!(mode(&rig.home.keys(id).join(&name)), 0o600, "{name}");
        }
        assert!(
            !names(&rig, id).iter().any(|name| name == "host-key"),
            "the server alone holds its host key"
        );
    }
    rig.life().end(&one).await.expect("ended");
    assert!(!rig.home.keys(&one).exists());
    assert!(rig.home.keys(&other).join("key").exists());
    rig.life().end(&other).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_server_that_nobody_can_reach_is_ended_again() {
    for (trouble, cause, says) in [
        (
            Trouble::AnotherHostKey,
            Cause::HostKey,
            "another host key than the one",
        ),
        (
            Trouble::Silent,
            Cause::NoConnection,
            "ssh did not work on the new server within",
        ),
        (
            Trouble::NoAddress,
            Cause::NoConnection,
            "no address for it yet",
        ),
    ] {
        let mut rig = Rig::new();
        rig.limits = SHORT;
        rig.fake.make_trouble(Operation::Start, trouble);
        let refusal = rig.life().start(&request()).await.expect_err("unusable");
        assert_eq!(refusal.cause, cause, "{refusal:?}");
        assert!(refusal.message.contains(says), "{refusal:?}");
        assert_eq!(rig.fake.starts(), 1);
        rig.assert_settled();
    }
}

#[tokio::test]
async fn a_provider_that_cannot_give_a_server_its_keys_is_not_asked_for_one() {
    let rig = Rig::new();
    rig.fake.take_no_keys();
    let refusal = rig.life().quote(&request()).await.expect_err("refused");
    assert_eq!(refusal.cause, Cause::Unsupported);
    let refusal = rig.life().start(&request()).await.expect_err("refused");
    assert_eq!(refusal.cause, Cause::Unsupported);
    assert_eq!((rig.fake.starts(), rig.records()), (0, Vec::new()));
}

#[tokio::test]
async fn a_server_that_boots_slowly_is_waited_for() {
    let rig = Rig::new();
    let heard = Mutex::new(Vec::new());
    let hear = |progress| heard.lock().expect("no panic").push(progress);
    let life = Lifecycle {
        progress: &hear,
        ..rig.life()
    };
    rig.fake.make_trouble(Operation::Address, Trouble::Offline);
    let from = rig.end_time(0);
    let started = life.start(&request()).await.expect("started").record;
    assert!(rig.end_time(0).duration_since(from) >= LIMITS.pause);
    assert_eq!(
        *heard.lock().expect("no panic"),
        [Progress::Made, Progress::Answered]
    );
    rig.life().end(&started.id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_stop_while_the_server_boots_ends_it() {
    let rig = Rig::new();
    rig.fake.make_trouble(Operation::Start, Trouble::Silent);
    let stop = Stop::default();
    let told = async {
        while rig.doors.as_ref().expect("doors").taken() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        stop.ask();
    };
    let (life, request) = (rig.life(), request());
    let (started, ()) = tokio::join!(life.start_until(&request, &stop), told);
    assert_eq!(started.expect_err("stopped").cause, Cause::Stopped);
    rig.assert_settled();
}

/// The provider's word that the server is gone comes first. Until then the key stays, and the proof.
#[tokio::test]
async fn a_key_stays_until_the_provider_says_that_the_server_is_gone() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    rig.fake.make_trouble(Operation::End, Trouble::Offline);
    rig.life().end(&id).await.expect_err("nobody confirmed it");
    assert!(rig.home.keys(&id).join("key").exists() && rig.home.proof(&id).exists());
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_key_that_cannot_be_deleted_is_said_and_tried_again() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    // The folder stays open to nobody's changes, so nothing in it can be deleted.
    let set = |mode| {
        let permissions = fs::Permissions::from_mode(mode);
        fs::set_permissions(rig.home.keys(&id), permissions).expect("chmod");
    };
    set(0o500);
    let refusal = rig.life().end(&id).await.expect_err("the key is left");
    assert_eq!(refusal.cause, Cause::KeyLeft);
    assert!(refusal.message.contains("is gone"), "{refusal:?}");
    assert_eq!(rig.fake.left(), [], "the server is gone all the same");
    assert_eq!(rig.server(&id).state, ServerState::Gone);
    assert!(rig.home.proof(&id).exists(), "so that it is tried again");

    let left = rig.recover().await;
    assert!(
        matches!(left.as_slice(), [Outcome::KeyLeft(why)] if why.cause == Cause::KeyLeft),
        "{left:?}"
    );
    set(0o700);
    assert_eq!(rig.recover().await, []);
    rig.assert_settled();
}
