//! Comparing the records with the provider: how long that may take, and what waits for it.

use std::time::{Duration, Instant};

use anyrig_base::lock::Lock;
use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Look, Outcome};
use anyrig_types::{cause::Cause, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

/// Far longer than the fake takes for an answer, and short enough to wait for.
const ANSWER: Duration = Duration::from_millis(1500);

#[tokio::test]
async fn a_provider_that_says_nothing_about_one_server_hides_no_other() {
    let rig = Rig::new();
    let silent = rig.start(&request()).await;
    let ended = rig.start(&request()).await;
    let provider_id = rig.server(&ended).provider_id.expect("an ID");
    rig.fake.end_in_console(&provider_id);
    rig.fake
        .make_trouble(Operation::IsGone, Trouble::NeverAnswers);
    let look = Look {
        answer: ANSWER,
        without: &[],
    };
    let began = Instant::now();
    let outcomes = rig.recover_within(look).await;
    assert!(began.elapsed() < ANSWER * 6, "it waits no longer");
    // Both are asked at once, so either of them can be the one without an answer.
    let ([Outcome::NoAnswer(why), other] | [other, Outcome::NoAnswer(why)]) = outcomes.as_slice()
    else {
        panic!("{outcomes:?}");
    };
    assert!(
        matches!(other, Outcome::Fine | Outcome::WentEarly),
        "{outcomes:?}"
    );
    assert_eq!(why.cause, Cause::Unreachable);
    assert_eq!(rig.server(&silent).state, ServerState::Proved);
    rig.recover().await;
    assert_eq!(rig.server(&ended).state, ServerState::Gone);
    // An end goes on by itself, whatever the look before it came to.
    rig.life().end(&silent).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_clean_up_does_not_begin_with_a_provider_that_says_nothing() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    crate::crashes::at(&rig, "ends", "end.recorded").kill();
    rig.fake
        .make_trouble(Operation::Account, Trouble::NeverAnswers);
    let look = Look {
        answer: ANSWER,
        without: &[],
    };
    let outcomes = rig.recover_within(look).await;
    assert!(
        matches!(outcomes.as_slice(), [Outcome::NoAnswer(_)]),
        "{outcomes:?}"
    );
    assert_eq!(rig.server(&id).state, ServerState::Ending);
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn what_the_provider_refuses_to_answer_is_no_word_about_the_server() {
    for trouble in [
        Trouble::Offline,
        Trouble::LostAnswer,
        Trouble::TooManyRequests,
        Trouble::LoginExpired,
    ] {
        let rig = Rig::new();
        let id = rig.start(&request()).await;
        rig.fake.make_trouble(Operation::IsGone, trouble);
        let outcomes = rig.recover().await;
        assert!(
            matches!(outcomes.as_slice(), [Outcome::NoAnswer(_)]),
            "{trouble:?}: {outcomes:?}"
        );
        assert_eq!(rig.recover().await, [Outcome::Fine]);
        rig.life().end(&id).await.expect("ended");
    }
}

#[tokio::test]
async fn a_look_leaves_the_servers_alone_that_somebody_is_about_to_end() {
    let rig = Rig::new();
    let (one, two) = (rig.start(&request()).await, rig.start(&request()).await);
    for id in [&one, &two] {
        rig.fake
            .end_in_console(&rig.server(id).provider_id.expect("an ID"));
    }
    let look = Look {
        answer: ANSWER,
        without: std::slice::from_ref(&one),
    };
    assert_eq!(rig.recover_within(look).await, [Outcome::WentEarly]);
    assert_eq!(rig.server(&one).state, ServerState::Proved);
    assert_eq!(rig.server(&two).state, ServerState::Gone);
    rig.life().end(&one).await.expect("ended");
    rig.assert_settled();
}

/// The service looks at each server again and again. A person who ends or extends one at that moment must not
/// hear that another anyrig is at work on it.
#[tokio::test]
async fn an_end_and_an_extension_wait_for_a_look() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let held = || {
        let look = Lock::try_take_to_look(&rig.home.lock(id.as_str()));
        let look = look.expect("it opens").expect("nobody has it");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(look);
        })
    };
    let look = held();
    let longer = rig.life().extend(&id, rig.end_time(HOURS + 1)).await;
    longer.expect("extended");
    look.join().expect("over");
    let look = held();
    rig.life().end(&id).await.expect("ended");
    look.join().expect("over");
    rig.assert_settled();
}

#[tokio::test]
async fn an_end_that_did_not_come_is_brought_about() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    rig.fake
        .break_timer(&rig.server(&id).provider_id.expect("an ID"));
    rig.fake
        .pass_time(SignedDuration::from_hours(HOURS) + SignedDuration::from_mins(1));
    // It may still be about to end.
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    rig.fake.pass_time(anyrig_types::server::LATE);
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}
