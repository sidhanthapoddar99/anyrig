//! Whose account it is. The login stays where AWS's own tools keep it: it is read from there, never copied and
//! never shown. What is kept in memory are keys that run out within hours.

mod files;
mod sso;

use std::{env, path::PathBuf};

use anyrig_base::clock::Clock;
use anyrig_http::Client;
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use tokio::sync::{Mutex, OnceCell};

use crate::{refused::Refused, sign::Keys};
use files::Source;

/// Keys that run out sooner than this are replaced first, so that none runs out on the way.
const SPARE: SignedDuration = SignedDuration::from_mins(5);

/// Where AWS's own tools keep a person's logins.
#[derive(Clone, Debug)]
pub struct Logins {
    pub config: PathBuf,
    pub credentials: PathBuf,
    /// A folder with one file for each sign-in through IAM Identity Center.
    pub sign_ins: PathBuf,
}

impl Logins {
    /// The files of the person who runs this, by the same variables that AWS's own tools read.
    ///
    /// A build for tests reads only what those variables name, and never the person's own files.
    pub fn of_this_user() -> Result<Self, Failure> {
        let named = |name: &str| {
            env::var_os(name)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        };
        let (config, credentials) = (
            named("AWS_CONFIG_FILE"),
            named("AWS_SHARED_CREDENTIALS_FILE"),
        );
        let refusal = |why: &str| {
            let fix = "Set AWS_CONFIG_FILE and AWS_SHARED_CREDENTIALS_FILE";
            no_login(why.to_owned(), fix.to_owned())
        };
        if cfg!(any(test, feature = "only-here")) {
            let (Some(config), Some(credentials)) = (config, credentials) else {
                return Err(refusal(
                    "This build is for tests, and no test named a login for it",
                ));
            };
            let sign_ins = config.with_file_name("sso").join("cache");
            return Ok(Self {
                config,
                credentials,
                sign_ins,
            });
        }
        let home = env::home_dir().filter(|path| path.is_absolute());
        let folder = home
            .ok_or_else(|| refusal("This user has no home folder"))?
            .join(".aws");
        Ok(Self {
            config: config.unwrap_or_else(|| folder.join("config")),
            credentials: credentials.unwrap_or_else(|| folder.join("credentials")),
            sign_ins: folder.join("sso").join("cache"),
        })
    }
}

/// One profile's login.
pub(crate) struct Login {
    pub(crate) profile: String,
    /// Those of the person who runs this, when none are named.
    logins: Option<Logins>,
    renewing: PathBuf,
    /// Read once, so that one program never changes from one account to another halfway.
    source: OnceCell<Source>,
    held: Mutex<Option<Held>>,
}

struct Held {
    keys: Keys,
    /// Never, for keys that a person made to stay.
    until: Option<Timestamp>,
}

impl Login {
    pub(crate) fn new(profile: String, logins: Option<Logins>, renewing: PathBuf) -> Self {
        Self {
            profile,
            logins,
            renewing,
            source: OnceCell::new(),
            held: Mutex::new(None),
        }
    }

    /// Keys that are good for a while.
    pub(crate) async fn keys(&self, client: &Client, clock: &dyn Clock) -> Result<Keys, Refused> {
        Ok(self.keys_until(client, clock).await?.0)
    }

    /// The same, with the moment they run out. A signed address ends with the keys that made it, whatever it
    /// says of itself.
    pub(crate) async fn keys_until(
        &self,
        client: &Client,
        clock: &dyn Clock,
    ) -> Result<(Keys, Option<Timestamp>), Refused> {
        let source = async || {
            let logins = self.logins.clone().map_or_else(Logins::of_this_user, Ok)?;
            files::read(&logins, &self.profile)
        };
        let source = self.source.get_or_try_init(source).await?;
        let mut held = self.held.lock().await;
        let soon = clock.now() + SPARE;
        if let Some(held) = &*held
            && held.until.is_none_or(|until| until > soon)
        {
            return Ok((held.keys.clone(), held.until));
        }
        let (keys, until) = match source {
            Source::Keys(keys) => (keys.clone(), None),
            Source::SignIn(sign_in) => {
                let (keys, until) = sign_in.keys(client, clock, self).await?;
                (keys, Some(until))
            }
        };
        *held = Some(Held {
            keys: keys.clone(),
            until,
        });
        Ok((keys, until))
    }

    /// What helps when AWS does not take these keys.
    pub(crate) fn how_to_log_in(&self) -> String {
        match self.source.get() {
            Some(Source::Keys(_)) => format!(
                "Give the profile another access key: aws configure --profile {}",
                word(&self.profile)
            ),
            _ => sign_in_again(&self.profile),
        }
    }
}

/// Signing in again, as the command of AWS's own tool.
fn sign_in_again(profile: &str) -> String {
    format!("Sign in again: aws sso login --profile {}", word(profile))
}

fn no_login(why: String, fix: String) -> Failure {
    Failure::new(FailureKind::NoLogin, why).with_fix(fix)
}

/// A word as a person can paste it into a shell.
pub(crate) fn word(text: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_.@/+".contains(c);
    if !text.is_empty() && text.chars().all(is_plain) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}
