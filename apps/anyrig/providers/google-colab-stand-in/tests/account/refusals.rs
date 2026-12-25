//! What Google refuses, and what anyrig may conclude from it.

use anyrig_google_colab_stand_in::{Fault, Start};
use anyrig_provider_contract::FailureKind;
use jiff::SignedDuration;

use crate::rig::Rig;

const ABUSE: &str = "Your account was blocked due to suspected abusive activity.";

#[tokio::test]
async fn an_error_of_a_start_gets_one_clear_cause() {
    for (code, reason, kind) in [
        (9, Some("TOO_MANY_ACTIVE_RUNTIMES"), FailureKind::QuotaFull),
        (9, Some("QUOTA_EXCEEDED_USAGE_TIME"), FailureKind::QuotaFull),
        (9, Some("NO_CAPACITY"), FailureKind::NoCapacity),
        // Nobody could tell a full Colab from a missing right.
        (9, None, FailureKind::NotAllowed),
        (8, None, FailureKind::RateLimited),
    ] {
        let rig = Rig::new();
        rig.stand_in.next_start(Start::Refused {
            code,
            reason,
            message: "Precondition check failed.",
        });
        let why = rig
            .colab
            .start(&rig.order("t4"))
            .await
            .expect_err("refused");
        assert_eq!(why.kind, kind, "{reason:?}: {why}");
        assert!(!why.may_have_happened());
        assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    }
}

#[tokio::test]
async fn after_a_sign_of_a_block_nothing_starts_until_a_person_has_looked() {
    for (code, reason, message) in [
        (9, Some("DENYLISTED"), "Precondition check failed."),
        (7, Some("INELIGIBLE_RUNTIME_SPEC"), "no"),
        (7, None, "The caller does not have permission"),
        (9, None, ABUSE),
    ] {
        let rig = Rig::new();
        rig.stand_in.next_start(Start::Refused {
            code,
            reason,
            message,
        });
        let why = rig
            .colab
            .start(&rig.order("t4"))
            .await
            .expect_err("refused");
        assert_eq!(why.kind, FailureKind::NotAllowed, "{message}");
        // The next command knows it too, and also a day later.
        rig.hands.move_by(SignedDuration::from_hours(24));
        let colab = rig.again();
        let why = colab.start(&rig.order("cpu")).await.expect_err("refused");
        assert_eq!(why.kind, FailureKind::NotAllowed, "{message}");
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{message}");

        // Good answers to every question lift nothing. Only a person does.
        let missing = colab.may_start(&rig.order("t4")).await;
        let missing = missing.expect_err("still blocked");
        let [why] = missing.as_slice() else {
            panic!("{missing:?}");
        };
        let fix = why.fix.as_deref().expect("a fix");
        assert!(fix.ends_with("anyrig unblock google-colab"), "{fix}");
        colab.start(&rig.order("t4")).await.expect_err("refused");
        let sign = colab.blocked().await.expect("known").expect("a sign");
        assert!(sign.since.is_some() && sign.look.contains("https://colab.research.google.com"));
        colab.unblock(&sign).await.expect("lifted");
        assert_eq!(colab.blocked().await, Ok(None));
        colab.start(&rig.order("t4")).await.expect("started");
    }
}

fn abuse() -> Fault {
    Fault::Refuse {
        status: 403,
        word: "PERMISSION_DENIED",
        reason: None,
        message: ABUSE,
    }
}

/// The person looked at the account, and while they did another program heard a second no.
#[tokio::test]
async fn a_sign_that_nobody_has_seen_is_not_lifted() {
    let rig = Rig::new();
    let colab = &rig.colab;
    rig.stand_in.fail("runtimes.list", abuse());
    colab.everything("colab").await.expect_err("refused");
    let seen = colab.blocked().await.expect("known").expect("a sign");
    assert!(seen.why.contains(ABUSE), "{}", seen.why);
    rig.hands.move_by(SignedDuration::from_mins(1));
    rig.stand_in.fail("runtimes.list", abuse());
    rig.again().everything("colab").await.expect_err("refused");
    colab.unblock(&seen).await.expect_err("another one came");
    colab.start(&rig.order("t4")).await.expect_err("refused");
    let now = colab.blocked().await.expect("known").expect("a sign");
    // It still says since when.
    assert_eq!((now.since, &now.why), (seen.since, &seen.why));
    colab.unblock(&now).await.expect("lifted");
    colab.start(&rig.order("t4")).await.expect("started");
}

#[tokio::test]
async fn a_damaged_note_stops_every_start_and_can_be_lifted() {
    let rig = Rig::new();
    rig.stand_in.fail("runtimes.list", abuse());
    rig.colab.everything("colab").await.expect_err("refused");
    let locks = std::fs::read_dir(rig.home.join("locks")).expect("the notes");
    let mut paths = locks.map(|file| file.expect("a note").path());
    let note = paths.find(|path| path.display().to_string().contains("-block-"));
    std::fs::write(note.expect("the note"), "{").expect("written");
    let why = rig.colab.start(&rig.order("t4")).await;
    assert_eq!(why.expect_err("refused").kind, FailureKind::NotAllowed);
    let sign = rig.colab.blocked().await.expect("known").expect("a sign");
    assert_eq!(sign.since, None);
    rig.colab.unblock(&sign).await.expect("lifted");
    rig.colab.start(&rig.order("t4")).await.expect("started");
}

/// The question about a block goes to nobody at Colab, because each one more can make it worse.
#[tokio::test]
async fn to_ask_about_a_block_asks_nothing_of_colab() {
    let rig = Rig::new();
    assert_eq!(rig.colab.blocked().await, Ok(None));
    assert_eq!(rig.stand_in.asked(), ["gcloud", "tokeninfo", "userinfo"]);
}

#[tokio::test]
async fn a_block_counts_whatever_was_asked() {
    let rig = Rig::new();
    rig.stand_in.fail(
        "runtimes.list",
        Fault::Refuse {
            status: 403,
            word: "PERMISSION_DENIED",
            reason: None,
            message: ABUSE,
        },
    );
    rig.colab.everything("colab").await.expect_err("refused");
    let why = rig
        .again()
        .start(&rig.order("t4"))
        .await
        .expect_err("refused");
    assert_eq!(why.kind, FailureKind::NotAllowed);
    assert_eq!(rig.stand_in.count("runtimes.create"), 0);
}

#[tokio::test]
async fn a_type_that_colab_had_none_of_is_not_asked_for_again_at_once() {
    let rig = Rig::new();
    rig.stand_in.next_start(Start::Refused {
        code: 9,
        reason: Some("NO_CAPACITY"),
        message: "none",
    });
    let why = rig
        .colab
        .start(&rig.order("a100"))
        .await
        .expect_err("refused");
    let fix = why.fix.expect("a fix");
    // The larger machine has the same card, so it is no way out.
    assert!(
        fix.contains("g4") && !fix.contains("a100-highmem") && !fix.contains("h100"),
        "{fix}"
    );
    let colab = rig.again();
    for same_card in ["a100", "a100-highmem"] {
        let why = colab.start(&rig.order(same_card)).await;
        assert_eq!(why.expect_err("a pause").kind, FailureKind::NoCapacity);
    }
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
    rig.hands.move_by(SignedDuration::from_mins(10));
    colab.start(&rig.order("a100")).await.expect("started");
}

#[tokio::test]
async fn after_a_limit_of_the_account_no_type_is_asked_for_at_once() {
    for (code, reason) in [
        (9, Some("TOO_MANY_ACTIVE_RUNTIMES")),
        (9, Some("QUOTA_EXCEEDED_USAGE_TIME")),
        (8, None),
        (3, None),
    ] {
        let rig = Rig::new();
        rig.stand_in.next_start(Start::Refused {
            code,
            reason,
            message: "no",
        });
        let refused = rig.colab.start(&rig.order("t4")).await;
        refused.expect_err("refused");
        let colab = rig.again();
        colab.start(&rig.order("cpu")).await.expect_err("a pause");
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{reason:?}");
        rig.hands.move_by(SignedDuration::from_mins(10));
        colab.start(&rig.order("cpu")).await.expect("started");
    }
}

#[tokio::test]
async fn a_web_page_in_place_of_an_answer_is_never_there_is_none() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    rig.stand_in
        .fail("runtimes.get", Fault::Garbage("<html>Sign in</html>"));
    let why = rig.colab.look(&machine.id).await.expect_err("not known");
    assert_eq!(why.kind, FailureKind::NoAnswer);
}

#[tokio::test]
async fn a_question_is_asked_again_and_a_start_is_not() {
    let rig = Rig::new();
    let busy = || Fault::Refuse {
        status: 503,
        word: "UNAVAILABLE",
        reason: None,
        message: "later",
    };
    rig.stand_in.fail("runtimes.list", busy());
    rig.stand_in.fail("runtimes.list", busy());
    rig.colab.everything("colab").await.expect("a list");
    assert_eq!(rig.stand_in.count("runtimes.list"), 3);

    rig.stand_in.fail("runtimes.create", busy());
    let why = rig
        .colab
        .start(&rig.order("t4"))
        .await
        .expect_err("no answer");
    assert!(why.may_have_happened());
    assert_eq!(rig.stand_in.count("runtimes.create"), 1);
}
