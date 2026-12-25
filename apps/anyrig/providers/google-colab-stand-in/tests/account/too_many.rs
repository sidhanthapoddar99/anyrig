//! What every program of this home hears when Google says that there were too many requests, and that nothing which has
//! limits of its own gets looser or slower by it.

use std::time::{Duration, Instant};

use anyrig_google_colab_stand_in::Fault;
use anyrig_provider_contract::FailureKind;
use anyrig_types::id::RecordId;
use jiff::SignedDuration;

use crate::rig::Rig;

const fn refuse(status: u16, word: &'static str) -> Fault {
    Fault::Refuse {
        status,
        word,
        reason: None,
        message: "no",
    }
}

#[tokio::test]
async fn a_refusal_of_any_request_slows_down_everybody() {
    for action in ["runtimes.list", "userinfo", "tokeninfo", "runtimes.create"] {
        let rig = Rig::new();
        assert!(rig.manners().rest().is_zero());
        rig.stand_in.fail(action, refuse(429, "RESOURCE_EXHAUSTED"));
        let order = rig.order("t4");
        let _ = match action {
            "runtimes.list" => rig.colab.everything("colab").await.map(drop),
            "runtimes.create" => rig.colab.start(&order).await.map(drop),
            _ => rig.colab.account_id().await.map(drop),
        };
        assert!(!rig.manners().rest().is_zero(), "{action}");
        assert!(rig.stand_in.sessions().is_empty());
    }
    let rig = Rig::new();
    rig.stand_in
        .fail("runtimes.list", refuse(503, "UNAVAILABLE"));
    rig.colab
        .everything("colab")
        .await
        .expect("the second came");
    assert!(rig.manners().rest().is_zero(), "it was not too many");
}

/// Google may count each request for a session, so not even an old token makes a second one.
#[tokio::test]
async fn a_start_whose_login_was_refused_goes_out_once() {
    let rig = Rig::new();
    rig.stand_in
        .fail("runtimes.create", refuse(401, "UNAUTHENTICATED"));
    let why = rig.colab.start(&rig.order("t4")).await;
    let why = why.expect_err("refused");
    assert_eq!(why.kind, FailureKind::LoginExpired, "{why}");
    assert!(why.message.contains("Nothing was started"), "{why}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    // It was no word about the account, so the next one goes at once, with a new token.
    let tokens = rig.stand_in.count("gcloud");
    rig.start("t4").await;
    assert_eq!(rig.stand_in.count("gcloud"), tokens + 1);
    assert_eq!(rig.stand_in.count("runtimes.create"), 2);
}

/// Colab's own pause is longer than the word that all programs share, and it does not end with that.
#[tokio::test]
async fn the_shared_word_shortens_no_pause_of_colab() {
    let rig = Rig::new();
    rig.stand_in
        .fail("runtimes.create", refuse(429, "RESOURCE_EXHAUSTED"));
    rig.colab
        .start(&rig.order("t4"))
        .await
        .expect_err("refused");
    let began = Instant::now();
    while !rig.manners().rest().is_zero() {
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "it is a short one"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    rig.hands.move_by(SignedDuration::from_mins(9));
    let why = rig.again().start(&rig.order("cpu")).await;
    assert_eq!(why.expect_err("a pause").kind, FailureKind::NoCapacity);
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
}

#[tokio::test]
async fn one_list_answers_for_all_sessions() {
    let rig = Rig::new();
    let mut ids = Vec::new();
    for part in 1..=3 {
        let tag = RecordId::from_parts(part, [1; 10]);
        ids.push(tag.as_str().replace('_', "-"));
        rig.stand_in.add(&ids[ids.len() - 1], "T4");
    }
    rig.stand_in.browser_starts("T4");
    rig.stand_in.page(10);
    let before = rig.stand_in.count("runtimes.list");
    let found = rig.colab.look_many("colab", &ids[..2]).await;
    let mut found: Vec<_> = found
        .expect("a list")
        .into_iter()
        .map(|one| one.id)
        .collect();
    found.sort();
    ids.truncate(2);
    ids.sort();
    assert_eq!(found, ids);
    assert_eq!(rig.stand_in.count("runtimes.list"), before + 1);
    assert_eq!(rig.stand_in.count("runtimes.get"), 0);
}
