//! Starts: what is asked, what becomes of an answer that is lost or late, and what stops further ones.

use anyrig_base::clock::Clock;
use anyrig_google_colab_stand_in::{Fault, Gpu, Start};
use anyrig_provider_contract::{FailureKind, Provider};
use jiff::SignedDuration;
use serde_json::json;

use crate::rig::{Rig, id_of};

#[tokio::test]
async fn a_start_asks_once_and_gives_the_session() {
    let rig = Rig::new();
    let order = rig.order("t4");
    let machine = rig.colab.start(&order).await.expect("started");
    assert_eq!(machine.id, id_of(&order.tag));
    assert_eq!((machine.tag, machine.pending), (Some(order.tag), true));
    assert_eq!(rig.stand_in.sessions(), [machine.id.as_str()]);
    let asked = rig.stand_in.last("runtimes.create");
    let spec = json!({ "variant": "VARIANT_GPU", "accelerator": "T4", "shape": "SHAPE_STANDARD" });
    assert_eq!(asked.json, json!({ "runtimeSpec": spec }));
    assert_eq!(asked.field("runtimeId"), Some(machine.id.as_str()));
    assert_eq!(asked.field("requestId").map(str::len), Some(36));
    assert_eq!(
        asked.header("x-goog-user-project"),
        Some("stand-in-project")
    );
    // The card itself is looked at before the start is finished.
    rig.colab
        .mark_proved(&machine.id)
        .await
        .expect("the right card");
    let seen = rig
        .again()
        .look(&machine.id)
        .await
        .expect("an answer")
        .expect("there");
    assert!(!seen.pending);
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
}

#[tokio::test]
async fn a_start_whose_answer_is_lost_is_found() {
    for fault in [
        Fault::Silent,
        Fault::Cut,
        Fault::Garbage("<html>Sign in to the hotel</html>"),
    ] {
        let rig = Rig::new();
        rig.stand_in.fail("runtimes.create", fault.clone());
        let machine = rig
            .start("t4")
            .await
            .unwrap_or_else(|why| panic!("{fault:?}: {why}"));
        assert_eq!(rig.stand_in.sessions(), [machine.id.as_str()]);
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{fault:?}");
    }
}

#[tokio::test]
async fn a_start_that_never_was_is_not_called_gone_too_early() {
    let rig = Rig::new();
    rig.stand_in.fail("runtimes.create", Fault::Lost);
    let order = rig.order("t4");
    let failure = rig.colab.start(&order).await.expect_err("no answer");
    assert!(failure.may_have_happened(), "{failure}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    // Once more than five minutes are over, and Google has no open request.
    rig.again()
        .find(&order.tag, "colab")
        .await
        .expect_err("five minutes are not over");
    rig.clock.pass(SignedDuration::from_mins(1));
    assert!(
        rig.again()
            .find(&order.tag, "colab")
            .await
            .expect("an answer")
            .is_empty()
    );
}

#[tokio::test]
async fn a_start_that_never_was_stays_open_while_google_lists_no_requests() {
    let rig = Rig::new();
    rig.stand_in.hides_operations();
    rig.stand_in.fail("runtimes.create", Fault::Lost);
    let order = rig.order("t4");
    let since = rig.clock.now();
    rig.colab.start(&order).await.expect_err("no answer");
    let id = id_of(&order.tag);
    rig.again()
        .find(&order.tag, "colab")
        .await
        .expect_err("nobody can tell");
    assert!(
        !rig.again()
            .is_gone(&id, &[], since)
            .await
            .expect("an answer")
    );
    rig.clock.pass(SignedDuration::from_hours(25));
    assert!(
        rig.again()
            .find(&order.tag, "colab")
            .await
            .expect("an answer")
            .is_empty()
    );
}

#[tokio::test]
async fn a_session_that_shows_up_late_is_found() {
    let rig = Rig::new();
    rig.stand_in
        .next_start(Start::After(SignedDuration::from_mins(10)));
    let order = rig.order("t4");
    let since = rig.clock.now();
    let failure = rig.colab.start(&order).await.expect_err("too late");
    assert!(failure.may_have_happened(), "{failure}");
    let id = id_of(&order.tag);
    assert!(
        !rig.again()
            .is_gone(&id, &[], since)
            .await
            .expect("an answer")
    );
    rig.clock.pass(SignedDuration::from_mins(10));
    let found = rig
        .again()
        .find(&order.tag, "colab")
        .await
        .expect("an answer");
    assert_eq!(
        found.first().map(|machine| machine.id.as_str()),
        Some(id.as_str())
    );
}

#[tokio::test]
async fn another_card_than_asked_is_no_start() {
    let rig = Rig::new();
    rig.stand_in.next_start(Start::Another("L4"));
    rig.start("t4").await.expect_err("another one");
    assert!(rig.stand_in.sessions().is_empty());
    // Google says T4, and the card says something else.
    let rig = Rig::new();
    rig.stand_in.next_gpu(Gpu {
        name: "NVIDIA L4".to_owned(),
        mebibytes: 23_034,
    });
    let machine = rig.start("t4").await.expect("started");
    rig.colab
        .mark_proved(&machine.id)
        .await
        .expect_err("another card");
    let seen = rig
        .again()
        .look(&machine.id)
        .await
        .expect("an answer")
        .expect("there");
    assert!(seen.pending);
}

#[tokio::test]
async fn nothing_is_asked_for_beside_a_session_of_the_browser() {
    let rig = Rig::new();
    rig.stand_in.browser_starts("L4");
    let failure = rig.start("t4").await.expect_err("one at a time");
    assert_eq!(failure.kind, FailureKind::QuotaFull, "{failure}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
}

#[tokio::test]
async fn nothing_is_asked_for_without_enough_units() {
    let rig = Rig::new();
    rig.stand_in.has_units(3.0);
    let failure = rig.start("t4").await.expect_err("too few");
    assert_eq!(failure.kind, FailureKind::QuotaFull, "{failure}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
}

#[tokio::test]
async fn a_sign_of_a_block_stops_every_further_start() {
    let signs = [
        (Some("DENYLISTED"), "no"),
        (None, "Your account shows suspected abusive activity."),
        (
            Some("INELIGIBLE_RUNTIME_SPEC"),
            "The caller does not have permission",
        ),
        (None, "The caller does not have permission"),
    ];
    for (reason, message) in signs {
        let rig = Rig::new();
        rig.stand_in.next_start(Start::Refused {
            code: 7,
            reason,
            message,
        });
        let failure = rig.start("t4").await.expect_err("refused");
        assert_eq!(failure.kind, FailureKind::NotAllowed, "{failure}");
        // Also for another type, and after the program starts again.
        rig.again()
            .start(&rig.order("l4"))
            .await
            .expect_err("stopped");
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{message}");
    }
}

#[tokio::test]
async fn a_full_colab_is_not_asked_again_at_once() {
    let rig = Rig::new();
    let message = "Precondition check failed.";
    rig.stand_in.next_start(Start::Refused {
        code: 9,
        reason: None,
        message,
    });
    rig.start("t4").await.expect_err("refused");
    rig.start("t4").await.expect_err("too early");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    rig.clock.pass(SignedDuration::from_mins(11));
    rig.start("t4").await.expect("started");
}
