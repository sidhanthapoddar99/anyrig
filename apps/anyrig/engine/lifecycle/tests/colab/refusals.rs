//! What Google refuses, and what the engine does and does not do then.

use anyrig_google_colab_stand_in::{Fault, Start};
use anyrig_lifecycle::Outcome;
use anyrig_types::{cause::Cause, money::Usd, server::ServerState};
use jiff::SignedDuration;

use crate::rig::Rig;

#[tokio::test]
async fn never_two_sessions_at_once() {
    let rig = Rig::new();
    let (one, two) = (Rig::at(rig.folder()), Rig::at(rig.folder()));
    let (first, second) = tokio::join!(one.try_start("t4"), two.try_start("cpu"));
    let started = [first.is_ok(), second.is_ok()];
    assert_eq!(started.iter().filter(|ok| **ok).count(), 1, "{started:?}");
    assert_eq!(rig.creates(), 1);
    rig.try_start("t4").await.expect_err("one runs");
    assert_eq!(rig.creates(), 1);
    let open = rig.servers();
    let open = open
        .iter()
        .find(|(_, one)| one.state == ServerState::Proved);
    rig.life()
        .end(&open.expect("one runs").0)
        .await
        .expect("ended");
    rig.assert_settled();
}

/// The person started one in the browser, which no record here knows of.
#[tokio::test]
async fn a_session_from_the_browser_takes_the_place_and_is_never_touched() {
    let rig = Rig::new();
    let id = rig.google().browser_starts("T4");
    rig.try_start("t4").await.expect_err("one runs");
    assert_eq!(rig.creates(), 0);
    assert_eq!(rig.recover().await, []);
    assert_eq!(rig.session(), id);
    rig.google().take_away(&id);
    rig.assert_settled();
}

#[tokio::test]
async fn a_sign_of_a_block_stops_every_start_and_no_end() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    let abuse = Fault::Refuse {
        status: 403,
        word: "PERMISSION_DENIED",
        reason: None,
        message: "Your account was blocked due to suspected abusive activity.",
    };
    rig.google().fail("runtimes.list", abuse);
    rig.life().end(&id).await.map(drop).unwrap_or_default();
    // The sign stands, and what runs can still be ended.
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
    let records = rig.records().len();
    for server_type in ["t4", "cpu"] {
        let why = rig.try_start(server_type).await.expect_err("blocked");
        assert_eq!(why.cause, Cause::NotAllowed, "{why:?}");
        assert!(why.fix.ends_with("anyrig unblock lab"), "{why:?}");
    }
    assert_eq!(rig.records().len(), records, "none counts as a start");
    assert_eq!(rig.creates(), 1);
}

/// Google gives another GPU than it was asked for. It is ended at once, and what it used counts.
#[tokio::test]
async fn another_gpu_is_ended_at_once_and_counted() {
    let rig = Rig::new();
    rig.google().next_start(Start::Another("L4"));
    let why = rig.try_start("t4").await.expect_err("not what was asked");
    assert!(why.message.contains("gave l4"), "{why:?}");
    rig.assert_settled();
    assert!(rig.spent() > Usd::ZERO, "it ran for a while");
    assert_eq!(rig.recover().await, []);
    assert_eq!(rig.creates(), 1);
}

/// The units that are left do not reach as far as the new end, so nothing is set aside and nothing moves.
#[tokio::test]
async fn an_extend_that_the_units_cannot_pay_for_changes_nothing() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    let (before, spent) = (rig.server(&id), rig.spent());
    rig.google().has_units(0.5);
    let later = before.reserved_end + SignedDuration::from_hours(2);
    let why = rig.life().extend(&id, later).await.expect_err("too few");
    assert_eq!(why.cause, Cause::QuotaFull, "{why:?}");
    assert_eq!((rig.server(&id), rig.spent()), (before, spent));
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}
