//! Ends, and when a session counts as gone.

use anyrig_base::clock::Clock;
use anyrig_google_colab_stand_in::{Fault, Start};
use anyrig_provider_contract::{FailureKind, OwnEnd};
use jiff::SignedDuration;

use crate::rig::Rig;

#[tokio::test]
async fn an_end_is_asked_for_until_google_has_answered() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    rig.stand_in.fail("runtimes.delete", Fault::Lost);
    rig.stand_in.fail("runtimes.delete", Fault::Cut);
    let started = machine.started_at.expect("the moment of the request");
    assert_eq!(
        rig.colab.is_gone(&machine.id, &[], started).await,
        Ok(false)
    );
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    assert_eq!(rig.stand_in.count("runtimes.delete"), 3);
    assert_eq!(rig.colab.is_gone(&machine.id, &[], started).await, Ok(true));
    // Ending what is gone succeeds.
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    assert!(rig.stand_in.sessions().is_empty());
}

#[tokio::test]
async fn a_session_on_the_list_is_not_gone_although_its_id_is_not_known() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    let started = machine.started_at.expect("the moment of the request");
    // Set only now, because the start looks at the list too.
    rig.stand_in.lists_ended_sessions(1);
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    assert_eq!(
        rig.colab.is_gone(&machine.id, &[], started).await,
        Ok(false)
    );
    assert_eq!(rig.colab.is_gone(&machine.id, &[], started).await, Ok(true));
}

#[tokio::test]
async fn half_a_list_proves_no_end() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    let started = machine.started_at.expect("the moment of the request");
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    for _ in 0..4 {
        rig.stand_in.fail("runtimes.list", Fault::Cut);
    }
    let gone = rig.colab.is_gone(&machine.id, &[], started).await;
    assert!(gone.expect_err("not known").may_have_happened());
}

#[tokio::test]
async fn a_session_that_colab_took_is_gone_only_after_five_minutes() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    let started = machine.started_at.expect("the moment of the request");
    rig.stand_in.take_away(&machine.id);
    let colab = rig.again();
    assert_eq!(colab.is_gone(&machine.id, &[], started).await, Ok(false));
    rig.hands.move_by(SignedDuration::from_mins(6));
    assert_eq!(colab.is_gone(&machine.id, &[], started).await, Ok(true));
}

#[tokio::test]
async fn an_end_that_google_refuses_is_not_asked_for_on_and_on() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    let refuse = |status: u16, word: &'static str| Fault::Refuse {
        status,
        word,
        reason: None,
        message: "no",
    };
    rig.stand_in
        .fail("runtimes.delete", refuse(403, "PERMISSION_DENIED"));
    let why = rig.colab.end(&machine.id, &[]).await;
    assert_eq!(why.expect_err("refused").kind, FailureKind::NotAllowed);
    assert_eq!(rig.stand_in.count("runtimes.delete"), 1);
    for _ in 0..3 {
        rig.stand_in
            .fail("runtimes.delete", refuse(429, "RESOURCE_EXHAUSTED"));
    }
    let why = rig.colab.end(&machine.id, &[]).await;
    assert_eq!(why.expect_err("refused").kind, FailureKind::RateLimited);
    assert_eq!(rig.stand_in.count("runtimes.delete"), 4);
    assert_eq!(rig.stand_in.sessions(), [machine.id]);
}

#[tokio::test]
async fn an_end_that_google_agreed_to_unseen_proves_nothing_yet() {
    let rig = Rig::new();
    // Google makes the session only after ten minutes, and shows nothing of it before.
    let late = SignedDuration::from_mins(10);
    rig.stand_in.next_start(Start::After(late));
    let order = rig.order("t4");
    rig.colab.start(&order).await.expect_err("too late");
    let id = order.tag.as_str().replace('_', "-");
    let asked_at = rig.hands.now() - SignedDuration::from_mins(5);
    rig.colab.end(&id, &[]).await.expect("Google knows none");
    rig.hands.move_by(SignedDuration::from_mins(1));
    assert_eq!(rig.colab.is_gone(&id, &[], asked_at).await, Ok(false));
    let may_come = rig.colab.may_still_come(&order.tag, "colab").await;
    assert_eq!(may_come, Ok(true));
    rig.hands.move_by(late);
    assert_eq!(rig.colab.is_gone(&id, &[], asked_at).await, Ok(false));
    assert_eq!(rig.stand_in.sessions(), [id]);
}

#[tokio::test]
async fn a_session_of_the_browser_is_never_ended() {
    let rig = Rig::new();
    let id = rig.stand_in.browser_starts("T4");
    rig.colab.end(&id, &[]).await.expect_err("refused");
    assert_eq!(rig.stand_in.sessions(), [id]);
    assert_eq!(rig.stand_in.count("runtimes.delete"), 0);
}

#[tokio::test]
async fn the_end_from_inside_is_googles_own_call() {
    let rig = Rig::new();
    assert_eq!(rig.colab.abilities().own_end, OwnEnd::ByCallFromInside);
    let inside = rig.colab.inside().expect("two texts");
    assert!(inside.end.contains("runtime.unassign()"));
    assert!(inside.test.contains("TBE_RUNTIME_ADDR") && !inside.test.contains("unassign()"));
    let machine = rig.start("cpu").await;
    assert_eq!(rig.colab.ends_from_inside(&machine.id).await, Ok(true));
}
