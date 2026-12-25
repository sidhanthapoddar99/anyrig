//! The login that gcloud holds, the balance that `colab` reads, and where a token must never stand.

use anyrig_google_colab_stand_in::{Fault, Login};
use anyrig_provider_contract::{FailureKind, Provider};
use jiff::SignedDuration;

use crate::rig::{Rig, run};

#[tokio::test]
async fn an_old_token_is_replaced_once() {
    let rig = Rig::new();
    let account = rig.colab.account_id().await.expect("known");
    rig.stand_in.forget_logins();
    // Google may be asked again whose account it is, and it stays the same one.
    rig.colab.everything("colab").await.expect("an answer");
    assert_eq!(rig.colab.account_id().await.expect("known"), account);
    let refuse = Fault::Refuse {
        status: 401,
        word: "UNAUTHENTICATED",
        reason: Some("ACCESS_TOKEN_EXPIRED"),
        message: "Request had invalid authentication credentials.",
    };
    rig.stand_in.fail("runtimes.list", refuse.clone());
    rig.stand_in.fail("runtimes.list", refuse);
    let before = rig.stand_in.count("runtimes.list");
    let failure = rig
        .colab
        .everything("colab")
        .await
        .expect_err("twice refused");
    assert_eq!(failure.kind, FailureKind::LoginExpired, "{failure}");
    assert_eq!(rig.stand_in.count("runtimes.list"), before + 2);
}

#[tokio::test]
async fn a_missing_login_is_told_from_one_that_ran_out() {
    for (login, kind) in [
        (Login::None, FailureKind::NoLogin),
        (Login::RunOut, FailureKind::LoginExpired),
    ] {
        let rig = Rig::new();
        rig.stand_in.login(login);
        let failure = rig.colab.account_id().await.expect_err("no login");
        assert_eq!(failure.kind, kind, "{failure}");
        assert!(rig.stand_in.asked().iter().all(|asked| asked == "gcloud"));
    }
}

#[tokio::test]
async fn without_a_project_nothing_goes_to_colab() {
    let rig = Rig::new();
    rig.stand_in.has_no_project();
    let failure = rig.colab.everything("colab").await.expect_err("no project");
    assert_eq!(failure.kind, FailureKind::NotSetUp, "{failure}");
    assert_eq!(rig.stand_in.count("runtimes.list"), 0);
}

#[tokio::test]
async fn no_token_is_ever_written_down_or_shown() {
    let rig = Rig::new();
    let machine = rig.start("t4").await.expect("started");
    let link = rig.link(&machine.id).await;
    run(&*link, "pass").await.0.expect("an answer");
    rig.stand_in.take_away(&machine.id);
    let failure = run(&*link, "pass").await.0.expect_err("gone");
    let shown = format!("{failure:?} {machine:?} {}", rig.written());
    for word in [
        "stand-in-account-token",
        "stand-in-session-token",
        "prod.colab.dev",
    ] {
        assert!(!shown.contains(word), "{word} stands in {shown}");
    }
}

#[tokio::test]
async fn the_balance_is_what_colab_prints() {
    let rig = Rig::new();
    rig.stand_in.has_units(12.5);
    rig.stand_in.colab_prints_a_notice();
    let billing = rig.colab.billing().expect("Colab has a balance");
    let balances = billing.balances().await.expect("known");
    assert_eq!(balances.len(), 1);
    assert_eq!(rig.stand_in.count("colab"), 1);
    rig.stand_in.uses("T4", 2.0);
    rig.stand_in.browser_starts("T4");
    rig.clock.pass(SignedDuration::from_hours(3));
    let later = billing.balances().await.expect("known");
    // Three hours at two units each.
    assert_ne!(later[0].left, balances[0].left);
    rig.stand_in.login(Login::None);
    billing
        .balances()
        .await
        .expect_err("not known, and not none");
}
