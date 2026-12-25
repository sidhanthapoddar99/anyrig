use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};

use anyrig_aws_stand_in::{Fault, aws_with, files};
use anyrig_provider_contract::{FailureKind, Provider};
use jiff::SignedDuration;
use serde_json::Value;

use crate::rig::Rig;

const KEYS: &str = "sso:GetRoleCredentials";
const RENEW: &str = "sso-oauth:CreateToken";
const WHO: &str = "sts:GetCallerIdentity";

impl Rig {
    fn sign_in(&self) -> PathBuf {
        let folder = fs::read_dir(files(&self.home).sign_ins).expect("read");
        folder.flatten().next().expect("one").path()
    }

    fn change_sign_in(&self, change: impl FnOnce(&mut Value)) {
        let text = fs::read(self.sign_in()).expect("read");
        let mut json = serde_json::from_slice(&text).expect("JSON");
        change(&mut json);
        fs::write(self.sign_in(), json.to_string()).expect("written");
    }
}

#[tokio::test]
async fn a_sign_in_gives_keys_that_are_used_until_they_run_out() {
    let rig = Rig::new();
    for _ in 0..3 {
        assert_eq!(rig.aws.account_id().await.as_deref(), Ok("account-1"));
    }
    assert_eq!(rig.stand_in.asked(), [KEYS, WHO, WHO, WHO]);
    rig.fake.switch_account("account-2");
    assert_eq!(
        rig.aws.account_id().await.as_deref(),
        Ok("account-2"),
        "AWS says which one it is"
    );
    rig.fake.pass_time(SignedDuration::from_mins(56));
    rig.aws.account_id().await.expect("new keys");
    assert_eq!((rig.times(KEYS), rig.times(RENEW)), (2, 0));
}

#[tokio::test]
async fn a_sign_in_is_renewed_where_awss_own_tools_look() {
    let rig = Rig::new();
    rig.fake.pass_time(SignedDuration::from_hours(3));
    rig.aws.account_id().await.expect("renewed");
    assert_eq!(rig.stand_in.asked(), [RENEW, KEYS, WHO]);
    let file = rig.sign_in();
    let now: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("JSON");
    assert_eq!(now["accessToken"], "token-1");
    assert_eq!(now["refreshToken"], "refresh-1");
    assert_eq!(now["expiresAt"], "2026-01-01T11:00:00Z");
    assert_eq!(
        now["startUrl"], "https://invented.example/start",
        "the rest stays"
    );
    let mode = fs::metadata(&file).expect("read").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    rig.again().account_id().await.expect("the next command");
    assert_eq!(rig.times(RENEW), 1);
}

/// Several accounts are asked at the same moment, and their profiles may share one sign-in.
#[tokio::test]
async fn a_sign_in_that_several_use_at_once_is_renewed_once() {
    let rig = Rig::new();
    rig.fake.pass_time(SignedDuration::from_hours(3));
    let all = [rig.again(), rig.again(), rig.again()];
    let (a, b, c) = tokio::join!(
        all[0].account_id(),
        all[1].account_id(),
        all[2].account_id()
    );
    for one in [a, b, c] {
        assert_eq!(one.as_deref(), Ok("account-1"));
    }
    assert_eq!(rig.times(RENEW), 1);
}

#[tokio::test]
async fn a_sign_in_that_awss_own_tool_renews_meanwhile_is_taken_from_the_file() {
    let rig = Rig::new();
    rig.fake.pass_time(SignedDuration::from_hours(3));
    let file = rig.sign_in();
    let old = fs::read(&file).expect("read");
    rig.aws.account_id().await.expect("renewed");
    let new = fs::read(&file).expect("read");
    // This renewal was used already, and the new file comes before AWS has said no.
    fs::write(&file, old).expect("written");
    rig.stand_in
        .fail(RENEW, Fault::Late(Duration::from_millis(500)));
    let next = rig.again();
    let tool = async {
        while rig.times(RENEW) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        fs::write(&file, new).expect("written");
    };
    let (id, ()) = tokio::join!(next.account_id(), tool);
    assert_eq!(id.as_deref(), Ok("account-1"));
}

#[tokio::test]
async fn a_sign_in_that_ran_out_names_the_command() {
    let says = |failure: anyrig_provider_contract::Failure| {
        assert_eq!(failure.kind, FailureKind::LoginExpired);
        assert_eq!(
            failure.fix.as_deref(),
            Some("Sign in again: aws sso login --profile test")
        );
        let shown = format!("{failure:?}");
        assert!(
            !["token-", "refresh-", "session-", "invented"]
                .iter()
                .any(|word| shown.contains(word)),
            "{shown}"
        );
    };
    let rig = Rig::new();
    rig.stand_in
        .fail(KEYS, Fault::Refuse(401, "UnauthorizedException"));
    says(rig.aws.account_id().await.expect_err("signed out"));
    rig.fake.pass_time(SignedDuration::from_hours(3));
    rig.stand_in
        .fail(RENEW, Fault::Refuse(400, "InvalidGrantException"));
    says(rig.aws.account_id().await.expect_err("not renewed"));
    let asked = rig.stand_in.asked().len();
    rig.change_sign_in(|json| json["registrationExpiresAt"] = "2026-01-01T01:00:00Z".into());
    says(rig.aws.account_id().await.expect_err("too old"));
    rig.change_sign_in(|json| *json = Value::Null);
    says(rig.aws.account_id().await.expect_err("broken"));
    fs::remove_file(rig.sign_in()).expect("removed");
    says(rig.aws.account_id().await.expect_err("signed out"));
    assert_eq!(rig.stand_in.asked().len(), asked, "nobody was asked");
}

#[tokio::test]
async fn a_profile_with_a_key_of_its_own_works_too() {
    let rig = Rig::new();
    let aws = aws_with(&rig.fake, &rig.home, files(&rig.home), "keys");
    aws.account_id().await.expect("an answer");
    assert_eq!(rig.stand_in.asked(), [WHO]);
    rig.stand_in
        .fail(WHO, Fault::Refuse(403, "InvalidClientTokenId"));
    let failure = aws.account_id().await.expect_err("taken away");
    assert_eq!(failure.kind, FailureKind::NoLogin);
    assert!(
        failure
            .fix
            .expect("a fix")
            .contains("aws configure --profile keys")
    );
    let nobody = aws_with(&rig.fake, &rig.home, files(&rig.home), "it's");
    let failure = nobody.account_id().await.expect_err("no such profile");
    assert_eq!(failure.kind, FailureKind::NoLogin);
    assert!(
        failure
            .fix
            .expect("a fix")
            .ends_with(r"--profile 'it'\''s'")
    );
}

/// Answers of the services that give keys, with something else in them.
#[tokio::test]
async fn keys_that_cannot_be_read_are_none() {
    let rig = Rig::new();
    for fault in [
        Fault::Cut,
        Fault::Silent,
        Fault::Garbage("{}"),
        Fault::Garbage("{\"roleCredentials\":{\"accessKeyId\":\"secret-thing\"}}"),
    ] {
        rig.stand_in.fail(KEYS, fault);
        let failure = rig.aws.account_id().await.expect_err("no keys");
        assert_eq!(failure.kind, FailureKind::NoAnswer);
        assert!(!failure.message.contains("secret-thing"), "{failure:?}");
    }
    assert_eq!(rig.times(WHO), 0);
}

/// The person's own login is never found by a test, whatever the test forgets.
#[test]
fn without_named_files_there_is_no_login() {
    const NAMES: [&str; 2] = ["AWS_CONFIG_FILE", "AWS_SHARED_CREDENTIALS_FILE"];
    if NAMES.iter().any(|name| std::env::var_os(name).is_some()) {
        let own = std::env::current_exe().expect("this test");
        let mut child = std::process::Command::new(own);
        child.args(["--exact", "logins::without_named_files_there_is_no_login"]);
        for name in NAMES {
            child.env_remove(name);
        }
        assert!(child.status().expect("it starts").success());
        return;
    }
    let refusal = anyrig_aws::Logins::of_this_user().expect_err("none was named");
    assert!(refusal.message.contains("for tests"), "{refusal:?}");
}
