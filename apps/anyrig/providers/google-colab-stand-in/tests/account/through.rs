//! Through which OAuth client a login came, and that nothing goes to Colab before Google has said it. Only an end does
//! not wait for that.

use std::fs;

use anyrig_google_colab_stand_in::{CLIENT_SECRET, Fault};
use anyrig_provider_contract::{Failure, FailureKind, link::Part};
use anyrig_types::money::Usd;
use jiff::SignedDuration;

use crate::rig::Rig;

/// The client of gcloud, which belongs to another program.
const ANOTHER: &str = "764086051850-another.apps.googleusercontent.com";

/// Everything that a command could ask, each as the first thing of a program.
async fn refusals(rig: &Rig) -> Vec<Failure> {
    let order = rig.order("t4");
    let id = "rec-01kdvdna00vczq3nn6nrnjbw9w";
    // Longer ago than a session can be missing on the list although it runs.
    let since = rig.hands.now_is() - SignedDuration::from_hours(1);
    let fresh = || rig.again();
    let link = fresh().link(id).await.expect("known").expect("a link");
    let billing = fresh();
    let billing = billing.billing().expect("a balance").balances().await;
    vec![
        fresh().account_id().await.expect_err("the account"),
        fresh().offers("colab").await.expect_err("the types"),
        fresh().everything("colab").await.expect_err("the list"),
        fresh().start(&order).await.expect_err("a start"),
        fresh().end(id, &[]).await.expect_err("an end"),
        fresh().is_gone(id, &[], since).await.expect_err("a look"),
        link.code("pass", &mut |_| {}).await.expect_err("a run"),
        billing.expect_err("the balance"),
    ]
}

fn assert_nothing_went_to_colab(rig: &Rig) {
    let asked = rig.stand_in.asked();
    let is_harmless = |one: &String| one == "gcloud" || one == "tokeninfo";
    assert!(asked.iter().all(is_harmless), "{asked:?}");
}

#[tokio::test]
async fn each_token_is_looked_at_once() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    rig.colab.everything("colab").await.expect("a list");
    assert_eq!(rig.stand_in.count("tokeninfo"), 1);
    let asked = rig.stand_in.asked();
    assert_eq!(asked[..2], ["gcloud", "tokeninfo"]);
    let look = rig.stand_in.last("tokeninfo");
    assert_eq!(look.host, "oauth2.googleapis.com");
    assert!(look.query.is_empty() && look.header("authorization").is_none());
    assert_eq!(look.form.len(), 1);
    rig.stand_in.forget_logins();
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    assert_eq!(rig.stand_in.count("tokeninfo"), 2);
}

#[tokio::test]
async fn a_login_through_another_client_never_reaches_colab() {
    let rig = Rig::new();
    rig.stand_in.signs_in_through(ANOTHER);
    for why in refusals(&rig).await {
        assert!(why.message.contains("your own OAuth client"), "{why}");
        assert!(!why.may_have_happened());
        assert!(!why.message.contains(ANOTHER), "{why}");
        let fix = why.fix.expect("a fix");
        assert!(fix.contains("--client-id-file="), "{fix}");
    }
    assert_nothing_went_to_colab(&rig);
}

/// A session is then no work of this login, so a person has to end it, and is told both ways.
#[tokio::test]
async fn an_end_through_another_client_is_refused_with_the_way_out() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    rig.stand_in.forget_logins();
    rig.stand_in.signs_in_through(ANOTHER);
    let since = rig.hands.now_is();
    // Before that "there is none" is no answer, and nobody is asked.
    rig.hands.move_by(SignedDuration::from_mins(6));
    let (id, colab) = (&machine.id, rig.again());
    let before = rig.stand_in.asked().len();
    for why in [
        colab.account_id().await.expect_err("the account"),
        colab.look(id).await.expect_err("a look"),
        colab.end(id, &[]).await.expect_err("an end"),
        colab.is_gone(id, &[], since).await.expect_err("a look"),
    ] {
        assert_eq!(why.kind, FailureKind::NoLogin, "{why}");
        let fix = why.fix.expect("a fix");
        assert!(fix.contains("--client-id-file="), "{fix}");
        let page = "end the session yourself, on https://colab.research.google.com";
        assert!(fix.contains(page), "{fix}");
    }
    let asked = rig.stand_in.asked();
    let is_harmless = |one: &String| one == "gcloud" || one == "tokeninfo";
    assert!(asked[before..].iter().all(is_harmless), "{asked:?}");
    assert_eq!(
        rig.stand_in.sessions(),
        std::slice::from_ref(id),
        "it runs on"
    );
}

/// What runs uses units until it ends, so an end and the looks that it needs go on when Google does not say
/// through which client the login came. All other work waits for that.
#[tokio::test]
async fn an_end_does_not_depend_on_the_answer_about_the_client() {
    let not_known = Fault::Refuse {
        status: 400,
        word: "",
        reason: None,
        message: "Invalid Value",
    };
    for fault in [
        Fault::Lost,
        Fault::Silent,
        Fault::Garbage("<html>"),
        Fault::Garbage("{}"),
        not_known,
    ] {
        let rig = Rig::new();
        let order = rig.order("t4");
        let id = rig.colab.start(&order).await.expect("started").id;
        let later = rig.hands.now_is() + SignedDuration::from_hours(3);
        rig.hands.move_by(SignedDuration::from_mins(6));
        for _ in 0..40 {
            rig.stand_in.fail("tokeninfo", fault.clone());
        }
        let before = rig.stand_in.count("tokeninfo");
        let colab = rig.again();
        let said = colab.account_id().await;
        assert_eq!(said, rig.colab.account_id().await, "{fault:?}");
        let there = colab.look(&id).await.expect("a look");
        assert!(there.is_some(), "{fault:?}");
        let found = colab.find(&order.tag, "colab").await.expect("a look");
        assert_eq!(found.len(), 1, "{fault:?}");
        assert_eq!(rig.stand_in.count("tokeninfo"), before + 1, "{fault:?}");

        // A silent one is asked four times by each of these, so there they stand for the others.
        if fault != Fault::Silent {
            let link = colab.link(&id).await.expect("known").expect("a link");
            let mut refused = vec![
                colab
                    .lasts_until(&id, later, Usd::ZERO)
                    .await
                    .expect_err("a later end"),
                link.code("pass", &mut |_| {}).await.expect_err("a run"),
                link.put("/content/x", Part::Whole, b"x")
                    .await
                    .expect_err("a push"),
                link.read("/content/x", 0..1).await.expect_err("a pull"),
            ];
            refused.push(colab.start(&rig.order("cpu")).await.expect_err("a start"));
            for why in refused {
                assert!(why.message.contains("login"), "{fault:?}: {why}");
                assert!(!why.may_have_happened(), "{fault:?}: {why}");
            }
        }

        let since = rig.hands.now_is();
        colab.end(&id, &[]).await.expect("ended");
        rig.hands.move_by(SignedDuration::from_mins(6));
        let is_gone = colab.is_gone(&id, &[], since).await;
        assert_eq!(is_gone, Ok(true), "{fault:?}");
        assert!(rig.stand_in.sessions().is_empty(), "{fault:?}");
        assert_eq!(rig.stand_in.count("runtimes.create"), 1, "{fault:?}");
    }
}

/// Somebody signs in anew while anyrig runs. The token from before is good until it is old.
#[tokio::test]
async fn a_new_token_of_another_client_is_noticed() {
    let rig = Rig::new();
    rig.colab.everything("colab").await.expect("a list");
    rig.stand_in.signs_in_through(ANOTHER);
    rig.colab.everything("colab").await.expect("a list");
    let before = rig.stand_in.count("runtimes.list");
    rig.hands.move_by(SignedDuration::from_mins(31));
    let why = rig.colab.everything("colab").await.expect_err("refused");
    assert_eq!(why.kind, FailureKind::NoLogin);
    assert_eq!(rig.stand_in.count("runtimes.list"), before);
}

#[tokio::test]
async fn a_login_without_a_right_says_which() {
    for right in ["openid", "cloud-platform", "colaboratory"] {
        let rig = Rig::new();
        rig.stand_in.login_lacks(right);
        let why = rig.colab.everything("colab").await.expect_err("refused");
        assert_eq!(why.kind, FailureKind::NoLogin);
        assert!(why.message.contains(right), "{why}");
        assert!(why.fix.expect("a fix").contains("--scopes="));
        assert_nothing_went_to_colab(&rig);
    }
    let rig = Rig::new();
    rig.stand_in.login_lacks("userinfo.email");
    rig.colab.account_id().await.expect("nothing needs it");
}

#[tokio::test]
async fn without_an_answer_nothing_goes_to_colab() {
    for fault in [
        Fault::Lost,
        Fault::Cut,
        Fault::Garbage("<html>"),
        Fault::Garbage("[1]"),
        Fault::Refuse {
            status: 503,
            word: "UNAVAILABLE",
            reason: None,
            message: "later",
        },
    ] {
        let rig = Rig::new();
        rig.stand_in.fail("tokeninfo", fault.clone());
        rig.colab.offers("colab").await.expect("the second came");
        let rig = Rig::new();
        for _ in 0..4 {
            rig.stand_in.fail("tokeninfo", fault.clone());
        }
        let why = rig.colab.start(&rig.order("t4")).await;
        let why = why.expect_err("refused");
        assert_eq!(why.kind, FailureKind::Unreachable, "{fault:?}: {why}");
        assert!(why.fix.expect("a fix").contains("sign in again"));
        assert_eq!(rig.stand_in.count("tokeninfo"), 4, "{fault:?}");
        assert_nothing_went_to_colab(&rig);
    }
}

#[tokio::test]
async fn a_token_that_google_does_not_know_is_not_used() {
    let rig = Rig::new();
    let no = Fault::Refuse {
        status: 400,
        word: "",
        reason: None,
        message: "Invalid Value",
    };
    rig.stand_in.fail("tokeninfo", no);
    let why = rig.colab.offers("colab").await.expect_err("refused");
    assert_eq!(why.kind, FailureKind::LoginExpired);
    assert_nothing_went_to_colab(&rig);
}

#[tokio::test]
async fn only_the_file_of_a_desktop_client_is_taken() {
    let id = "100000000001-standin.apps.googleusercontent.com";
    let web = format!(r#"{{"web":{{"client_id":"{id}","client_secret":"{CLIENT_SECRET}"}}}}"#);
    let strange =
        format!(r#"{{"installed":{{"client_id":"x\ny","client_secret":"{CLIENT_SECRET}"}}}}"#);
    let cut = format!(r#"{{"installed":{{"client_secret":"{CLIENT_SECRET}"#);
    for text in ["{}", "", web.as_str(), &strange, &cut] {
        let rig = Rig::new();
        fs::write(&rig.client, text).expect("written");
        let why = rig.colab.account_id().await.expect_err("refused");
        assert_eq!(why.kind, FailureKind::NotSetUp, "{text}: {why}");
        assert!(!format!("{why:?}").contains(CLIENT_SECRET), "{why:?}");
        assert!(rig.stand_in.asked().is_empty(), "{text}");
    }
}

#[tokio::test]
async fn the_secret_of_the_client_goes_nowhere() {
    let rig = Rig::new();
    rig.start("t4").await;
    for action in rig.stand_in.asked() {
        let asked = format!("{:?}", rig.stand_in.last(&action));
        assert!(!asked.contains(CLIENT_SECRET), "{asked}");
    }
    let kept = rig.kept();
    assert!(!kept.contains(CLIENT_SECRET) && !kept.contains("googleusercontent"));
}
