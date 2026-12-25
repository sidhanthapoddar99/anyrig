//! The login that gcloud holds.

use anyrig_google_colab_stand_in::{Fault, Login};
use anyrig_provider_contract::FailureKind;

use crate::rig::Rig;

#[tokio::test]
async fn the_account_is_the_one_that_google_names() {
    let rig = Rig::new();
    rig.stand_in.is_account("123");
    assert_eq!(rig.colab.account_id().await.as_deref(), Ok("123"));
    // The same login is asked for no second time.
    assert_eq!(rig.colab.account_id().await.as_deref(), Ok("123"));
    assert_eq!(rig.stand_in.count("userinfo"), 1);
    assert_eq!(rig.stand_in.count("gcloud"), 1);
}

#[tokio::test]
async fn a_token_that_google_refuses_is_replaced_once() {
    let rig = Rig::new();
    rig.colab.everything("colab").await.expect("a list");
    rig.stand_in.forget_logins();
    let before = rig.stand_in.count("runtimes.list");
    rig.colab.everything("colab").await.expect("a list");
    assert_eq!(rig.stand_in.count("runtimes.list"), before + 2);

    let no = || Fault::Refuse {
        status: 401,
        word: "UNAUTHENTICATED",
        reason: None,
        message: "no",
    };
    rig.stand_in.fail("runtimes.list", no());
    rig.stand_in.fail("runtimes.list", no());
    let why = rig.colab.everything("colab").await.expect_err("refused");
    assert_eq!(why.kind, FailureKind::LoginExpired);
    let fix = why.fix.expect("a fix");
    assert!(
        fix.contains("application-default login --client-id-file="),
        "{fix}"
    );
}

#[tokio::test]
async fn a_missing_login_and_one_that_ran_out_are_told_apart() {
    for (login, kind) in [
        (Login::None, FailureKind::NoLogin),
        (Login::RunOut, FailureKind::LoginExpired),
    ] {
        let rig = Rig::new();
        rig.stand_in.login(login);
        let why = rig.colab.account_id().await.expect_err("refused");
        assert_eq!(why.kind, kind);
    }
}

#[tokio::test]
async fn without_a_client_of_ones_own_no_token_is_asked_for() {
    let rig = Rig::new();
    let colab = rig.without_client();
    let why = colab.account_id().await.expect_err("refused");
    assert_eq!(why.kind, FailureKind::NotSetUp);
    // A login that is there already came through the client of another program.
    let fix = why.fix.expect("a fix");
    assert!(fix.contains("sign in with it, also when"), "{fix}");
    assert_eq!(rig.stand_in.count("gcloud"), 0);
    assert_eq!(colab.sign_in(), None);
}

#[tokio::test]
async fn the_sign_in_is_gclouds_own_in_a_folder_of_its_own() {
    let rig = Rig::new();
    let sign_in = rig.colab.sign_in().expect("a sign-in");
    assert_eq!(sign_in.program, rig.stand_in.gcloud());
    assert_eq!(sign_in.args[..3], ["auth", "application-default", "login"]);
    assert!(sign_in.args[3].starts_with("--client-id-file="));
    let [(name, folder)] = sign_in.env.as_slice() else {
        panic!("{:?}", sign_in.env);
    };
    assert_eq!(name, "CLOUDSDK_CONFIG");
    assert!(folder.ends_with("/.config/gcloud-colab"), "{folder}");
}

#[tokio::test]
async fn an_account_without_a_project_says_what_to_do() {
    let rig = Rig::new();
    rig.stand_in.has_no_project();
    let why = rig.colab.offers("colab").await.expect_err("refused");
    assert_eq!(why.kind, FailureKind::NotSetUp);
    let fix = why.fix.expect("a fix");
    assert!(fix.contains("config set project"), "{fix}");
    assert!(
        fix.contains("https://console.cloud.google.com/apis/library/colaboratory.googleapis.com"),
        "{fix}"
    );
}

#[tokio::test]
async fn no_token_is_ever_kept_or_shown() {
    let rig = Rig::new();
    let machine = rig.start("t4").await;
    rig.stand_in.fail(
        "runtimes.list",
        Fault::Refuse {
            status: 403,
            word: "PERMISSION_DENIED",
            reason: None,
            message: "the login ya29.abcdef may not",
        },
    );
    let why = rig.colab.everything("colab").await.expect_err("refused");
    assert!(!why.message.contains("ya29"), "{why}");
    for text in [rig.kept(), format!("{machine:?}"), format!("{why:?}")] {
        assert!(!text.contains("stand-in-account-token"), "{text}");
        assert!(!text.contains("stand-in-session-token"), "{text}");
        // Nor whose account it is.
        assert!(!text.contains("100000000000000000001"), "{text}");
    }
    let asked = rig.stand_in.last("runtimes.create");
    assert_eq!(
        asked.header("x-goog-user-project"),
        Some("stand-in-project")
    );
    let agent = asked.header("user-agent").expect("a name");
    assert!(agent.starts_with("anyrig/"), "{agent}");
}
