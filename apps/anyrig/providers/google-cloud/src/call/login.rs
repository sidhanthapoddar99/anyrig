//! The login: a named configuration of gcloud, and a token that gcloud itself gives for it.
//!
//! No file of gcloud is read, because the shape of its database of logins is not documented. The token stays in
//! memory until Google refuses it. It is never written, never an argument of a program and in no message.

use std::{path::PathBuf, process::Stdio, time::Duration};

use anyrig_provider_contract::{Failure, FailureKind};
use serde_json::Value;
use tokio::{
    process::Command,
    sync::{Mutex, OnceCell},
};

use crate::call::words::{is_project, word};

/// gcloud is a large program in Python, and it may ask Google for a new token.
const PATIENCE: Duration = Duration::from_secs(20);
/// All that gcloud gets from this program's surroundings. A `CLOUDSDK_…` variable wins over the configuration,
/// so any other one could lead a start to another project.
const HANDED_ON: [&str; 9] = [
    "PATH",
    "HOME",
    "CLOUDSDK_CONFIG",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
];
/// A build for tests starts no gcloud that a test did not name.
const ONLY_HERE: bool = cfg!(any(test, feature = "only-here"));

/// What the configuration names.
pub(crate) struct About {
    pub(crate) project: String,
    /// Only for the commands that a person is shown.
    pub(crate) account: Option<String>,
}

/// It has no `Debug`, because the token is in it.
pub(crate) struct Login {
    /// The name of the configuration.
    pub(crate) profile: String,
    /// The program, or the `gcloud` that the system finds.
    program: Option<PathBuf>,
    about: OnceCell<About>,
    token: Mutex<Option<String>>,
}

impl Login {
    pub(crate) fn new(profile: String, program: Option<PathBuf>) -> Self {
        Self {
            profile,
            program,
            about: OnceCell::new(),
            token: Mutex::new(None),
        }
    }

    pub(crate) async fn about(&self) -> Result<&About, Failure> {
        let ask = async || {
            let said = self.gcloud(&["config", "list", "--format=json"]).await?;
            self.read_about(&said)
        };
        self.about.get_or_try_init(ask).await
    }

    pub(crate) async fn project(&self) -> Result<&str, Failure> {
        Ok(&self.about().await?.project)
    }

    /// The token that is held, or a new one. Several questions at once wait for one gcloud.
    pub(crate) async fn token(&self) -> Result<String, Failure> {
        let mut held = self.token.lock().await;
        if let Some(token) = &*held {
            return Ok(token.clone());
        }
        let said = self
            .gcloud(&["auth", "print-access-token", "--quiet"])
            .await?;
        let token = said.trim();
        // It goes into a header. What gcloud printed is not repeated, because it may be a login.
        let is_token = !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_graphic());
        if !is_token {
            return Err(Failure::new(
                FailureKind::NoLogin,
                "gcloud gave no token that can be used",
            )
            .with_fix(self.sign_in()));
        }
        *held = Some(token.to_owned());
        Ok(token.to_owned())
    }

    /// Google refused this token. Another one that came in the meantime stays.
    pub(crate) async fn forget(&self, token: &str) {
        let mut held = self.token.lock().await;
        if held.as_deref() == Some(token) {
            *held = None;
        }
    }

    pub(crate) fn expired(&self) -> Failure {
        let why = format!(
            "Google takes the login of the configuration {} no more",
            self.profile
        );
        Failure::new(FailureKind::LoginExpired, why).with_fix(self.sign_in())
    }

    fn sign_in(&self) -> String {
        format!(
            "Log in again: gcloud auth login --configuration={}",
            word(&self.profile)
        )
    }

    fn read_about(&self, said: &str) -> Result<About, Failure> {
        let said: Value = serde_json::from_str(said).map_err(|_| {
            let why = "gcloud's list of its configuration cannot be read";
            Failure::new(FailureKind::NoLogin, why)
                .with_fix("Look at it yourself: gcloud config list --format=json")
        })?;
        let core = |name: &str| {
            let value = said.pointer(&format!("/core/{name}"))?.as_str()?;
            (!value.is_empty()).then(|| value.to_owned())
        };
        let profile = word(&self.profile);
        let project = core("project").ok_or_else(|| {
            let why = format!("The configuration {} names no project", self.profile);
            Failure::new(FailureKind::NotSetUp, why).with_fix(format!(
                "Name one: gcloud config set project <project> --configuration={profile}"
            ))
        })?;
        // It becomes a part of every address.
        if !is_project(&project) {
            let why = format!(
                "The configuration {} names the project {project:?}, and that is no project's ID",
                self.profile
            );
            return Err(Failure::new(FailureKind::NotSetUp, why).with_fix(format!(
                "Name the ID and not the title: gcloud config set project <project> --configuration={profile}"
            )));
        }
        Ok(About {
            project,
            account: core("account"),
        })
    }

    async fn gcloud(&self, args: &[&str]) -> Result<String, Failure> {
        if ONLY_HERE && self.program.as_ref().is_none_or(|path| path.is_relative()) {
            return Err(Failure::new(
                FailureKind::NoLogin,
                "This build is for tests and starts no gcloud that a test did not name",
            ));
        }
        let program = self
            .program
            .clone()
            .unwrap_or_else(|| PathBuf::from("gcloud"));
        let mut command = Command::new(program);
        command
            .args(args)
            .arg(format!("--configuration={}", self.profile))
            .env_clear()
            .envs(HANDED_ON.iter().filter_map(|name| {
                let value = std::env::var_os(name)?;
                Some((name, value))
            }))
            // It must never wait for a person who does not see its question.
            .env("CLOUDSDK_CORE_DISABLE_PROMPTS", "1")
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let done = match tokio::time::timeout(PATIENCE, command.output()).await {
            Ok(Ok(done)) => done,
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Failure::new(
                    FailureKind::NoLogin,
                    "The program gcloud is not on this computer, and anyrig logs in with it",
                )
                .with_fix(
                    "Install the Google Cloud CLI, https://cloud.google.com/sdk/docs/install, then: \
                     gcloud auth login",
                ));
            }
            Ok(Err(error)) => {
                let why = format!("gcloud cannot be started: {error}");
                return Err(Failure::new(FailureKind::NoLogin, why));
            }
            Err(_) => {
                let why = format!("gcloud gave no answer in {} seconds", PATIENCE.as_secs());
                return Err(Failure::new(FailureKind::Unreachable, why));
            }
        };
        if done.status.success() {
            return String::from_utf8(done.stdout)
                .map_err(|_| Failure::new(FailureKind::NoLogin, "What gcloud printed is no text"));
        }
        Err(self.gcloud_refused(&String::from_utf8_lossy(&done.stderr)))
    }

    /// Only its errors are read, and never what it printed for its caller.
    fn gcloud_refused(&self, errors: &str) -> Failure {
        let is_about_sign_in = ["gcloud auth login", "Reauthentication", "invalid_grant"]
            .iter()
            .any(|words| errors.contains(words));
        if is_about_sign_in {
            return self.expired();
        }
        let line = errors.lines().map(str::trim).find(|line| !line.is_empty());
        let line: String = line
            .unwrap_or("it did not say why")
            .chars()
            .take(300)
            .collect();
        let why = format!(
            "gcloud gives no login for the configuration {}: {line}",
            self.profile
        );
        Failure::new(FailureKind::NoLogin, why)
            .with_fix("See which there are: gcloud config configurations list")
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A gcloud that says this, and writes down with what it was started.
    fn login(folder: &std::path::Path, script: &str) -> Login {
        let program = folder.join("gcloud");
        let text = format!("#!/bin/sh\nenv > '{}/env'\n{script}\n", folder.display());
        std::fs::write(&program, text).expect("written");
        let mode = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&program, mode).expect("it can be started");
        Login::new("work".to_owned(), Some(program))
    }

    #[tokio::test]
    async fn a_refusal_of_gcloud_never_repeats_what_it_printed() {
        let folder = tempfile::tempdir().expect("a folder");
        let secret = "ya29.secret-token";
        for (script, kind) in [
            (
                format!("echo {secret}; echo broken >&2; exit 1"),
                FailureKind::NoLogin,
            ),
            (
                format!("echo {secret}; echo 'run: gcloud auth login' >&2; exit 1"),
                FailureKind::LoginExpired,
            ),
            (format!("echo '{secret} and more'"), FailureKind::NoLogin),
        ] {
            let login = login(folder.path(), &script);
            let no = login.token().await.expect_err("refused");
            assert_eq!(no.kind, kind, "{script}");
            assert!(!format!("{no:?}").contains("secret"), "{no:?}");
        }
    }

    #[tokio::test]
    async fn a_token_is_held_until_google_refuses_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let count = folder.path().join("count");
        let count = count.display();
        let login = login(
            folder.path(),
            &format!("echo x >> '{count}'; echo token-$(wc -l < '{count}' | tr -d ' ')"),
        );
        assert_eq!(login.token().await.expect("a token"), "token-1");
        assert_eq!(login.token().await.expect("a token"), "token-1");
        login.forget("another").await;
        assert_eq!(login.token().await.expect("a token"), "token-1");
        login.forget("token-1").await;
        assert_eq!(login.token().await.expect("a token"), "token-2");
        let env = std::fs::read_to_string(folder.path().join("env")).expect("its surroundings");
        assert!(!env.contains("CLOUDSDK_CORE_PROJECT"));
    }

    #[test]
    fn only_the_id_of_a_project_goes_into_an_address() {
        let login = Login::new("work".to_owned(), None);
        let good = r#"{"core": {"project": "my-project-1", "account": "a@example.com"}}"#;
        assert_eq!(
            login.read_about(good).expect("it is read").project,
            "my-project-1"
        );
        for bad in [
            "{}",
            r#"{"core": {"project": "../x"}}"#,
            r#"{"core": {"project": ""}}"#,
        ] {
            assert!(login.read_about(bad).is_err(), "{bad}");
        }
    }
}
