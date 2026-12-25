//! Starts: one request each, and never a session that nobody knows of.

use anyrig_google_colab_stand_in::{Fault, Gpu, Start};
use anyrig_provider_contract::{FailureKind, Order};
use jiff::SignedDuration;

use crate::rig::Rig;

fn id(order: &Order) -> String {
    order.tag.as_str().replace('_', "-")
}

#[tokio::test]
async fn a_start_gives_the_session_that_was_asked_for() {
    let rig = Rig::new();
    let order = rig.order("t4");
    let machine = rig.colab.start(&order).await.expect("started");
    assert_eq!(machine.id, id(&order));
    assert_eq!(machine.tag.as_ref(), Some(&order.tag));
    assert!(machine.pending && machine.parts.is_empty());
    let asked = rig.stand_in.last("runtimes.create");
    assert_eq!(asked.json["runtimeSpec"]["accelerator"], "T4");
    assert_eq!(asked.json["runtimeSpec"]["shape"], "SHAPE_STANDARD");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);

    rig.colab.mark_proved(&machine.id).await.expect("proved");
    // The next command knows that too.
    let machine = rig.again().look(&machine.id).await.expect("an answer");
    assert!(!machine.expect("it runs").pending);
}

#[tokio::test]
async fn an_answer_that_got_lost_still_finds_the_session() {
    for fault in [
        Fault::Cut,
        Fault::Silent,
        Fault::Garbage("<html>Sign in</html>"),
    ] {
        let rig = Rig::new();
        rig.stand_in.fail("runtimes.create", fault.clone());
        let machine = rig.start("t4").await;
        assert_eq!(rig.stand_in.sessions(), [machine.id], "{fault:?}");
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{fault:?}");
    }
}

#[tokio::test]
async fn a_start_that_never_happened_is_not_known_until_google_says_so() {
    let rig = Rig::new();
    rig.stand_in.fail("runtimes.create", Fault::Lost);
    let order = rig.order("t4");
    let why = rig.colab.start(&order).await.expect_err("no answer");
    assert!(why.may_have_happened(), "{why}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    // More than five minutes are over, and Google works on no request any more.
    rig.hands.move_by(SignedDuration::from_mins(1));
    let found = rig.again().find(&order.tag, "colab").await;
    assert_eq!(found, Ok(Vec::new()));
}

#[tokio::test]
async fn without_the_list_of_requests_a_lost_start_stays_open_for_a_day() {
    let rig = Rig::new();
    rig.stand_in.hides_operations();
    rig.stand_in.fail("runtimes.create", Fault::Lost);
    let order = rig.order("t4");
    rig.colab.start(&order).await.expect_err("no answer");
    let colab = rig.again();
    let found = colab.find(&order.tag, "colab").await;
    assert!(found.expect_err("not known").may_have_happened());
    rig.hands.move_by(SignedDuration::from_hours(24));
    let found = colab.find(&order.tag, "colab").await;
    assert_eq!(found, Ok(Vec::new()));
}

#[tokio::test]
async fn a_session_that_shows_up_late_is_found_as_an_unfinished_start() {
    let rig = Rig::new();
    let late = SignedDuration::from_mins(10);
    rig.stand_in.next_start(Start::After(late));
    let order = rig.order("t4");
    let why = rig.colab.start(&order).await.expect_err("too late");
    assert!(why.may_have_happened(), "{why}");
    rig.hands.move_by(late);
    let found = rig.again().find(&order.tag, "colab").await;
    let found = found.expect("an answer");
    let [machine] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert!(machine.pending && machine.started_at.is_some());
}

#[tokio::test]
async fn another_gpu_than_asked_is_ended_again() {
    let rig = Rig::new();
    rig.stand_in.next_start(Start::Another("T4"));
    let why = rig
        .colab
        .start(&rig.order("l4"))
        .await
        .expect_err("refused");
    assert_eq!(why.kind, FailureKind::NoCapacity);
    // It ran for a moment, and that is never nothing.
    assert!(why.spent.is_some_and(|spent| spent.micros() > 0), "{why:?}");
    assert!(rig.stand_in.sessions().is_empty());
}

#[tokio::test]
async fn another_gpu_is_refused_too_when_the_answer_to_the_start_was_lost() {
    let rig = Rig::new();
    let late = SignedDuration::from_mins(10);
    rig.stand_in.next_start(Start::AnotherAfter("L4", late));
    let order = rig.order("t4");
    rig.colab.start(&order).await.expect_err("too late");
    rig.hands.move_by(late);
    // Whoever finds it by its tag does not know what was asked for, so the end of the start compares it.
    let found = rig.again().find(&order.tag, "colab").await.expect("found");
    let why = rig.colab.mark_proved(&found[0].id).await;
    let why = why.expect_err("another machine");
    assert_eq!(why.kind, FailureKind::NoCapacity, "{why}");
    let machine = rig.colab.look(&found[0].id).await.expect("an answer");
    assert!(machine.expect("it runs").pending);
}

#[tokio::test]
async fn the_card_itself_is_asked_before_a_start_is_finished() {
    let rig = Rig::new();
    rig.stand_in.next_gpu(Gpu {
        name: "Tesla T4".to_owned(),
        mebibytes: 15_360,
    });
    let machine = rig.start("l4").await;
    let why = rig
        .colab
        .mark_proved(&machine.id)
        .await
        .expect_err("refused");
    assert!(why.message.contains("Tesla T4"), "{why}");
    let machine = rig.colab.look(&machine.id).await.expect("an answer");
    assert!(machine.expect("it runs").pending);
}

#[tokio::test]
async fn one_session_at_a_time_also_from_the_browser() {
    let rig = Rig::new();
    rig.stand_in.browser_starts("T4");
    let why = rig
        .colab
        .start(&rig.order("l4"))
        .await
        .expect_err("refused");
    assert_eq!(why.kind, FailureKind::QuotaFull);
    assert!(why.message.contains("t4"), "{why}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
}

#[tokio::test]
async fn two_starts_at_once_ask_for_one_session() {
    let rig = Rig::new();
    let (first, second) = (rig.order("t4"), rig.order("t4"));
    let other = rig.again();
    let both = tokio::join!(rig.colab.start(&first), other.start(&second));
    assert!(both.0.is_ok() != both.1.is_ok(), "{both:?}");
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
}

#[tokio::test]
async fn an_end_that_the_plan_does_not_allow_is_refused() {
    let rig = Rig::new();
    let mut order = rig.order("cpu");
    order.end = order.end + SignedDuration::from_hours(11);
    let why = rig.colab.start(&order).await.expect_err("too long");
    assert_eq!(why.kind, FailureKind::Unsupported);
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
    rig.stand_in.has_tier("SUBSCRIPTION_TIER_PRO_PLUS");
    rig.colab.start(&order).await.expect("started");
}
