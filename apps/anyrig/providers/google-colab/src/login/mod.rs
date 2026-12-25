//! Whose account it is. gcloud, Google's own tool, holds the login. anyrig asks it for a short token each time
//! and keeps that in memory only.
//!
//! The person signs in with an OAuth client of their own, because Google wants to know by it which program
//! asks. anyrig never uses the client of gcloud or of another program for that, and asks Google about each new token
//! whether it came through theirs.

pub(crate) mod programs;
pub(crate) mod sign_in;
mod through;

use std::{
    env,
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
    time::Duration,
};

use anyrig_base::{
    clock::Clock,
    manners::{EVERYWHERE, Manners},
};
use anyrig_http::Client;
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use tokio::sync::{Mutex, OnceCell};

use crate::{
    google::refused::short,
    login::programs::{Programs, place, run},
};

/// A profile with this name means the folder that gcloud uses by itself.
const USUAL: &str = "default";
const LIMIT: Duration = Duration::from_secs(20);
/// Google's tokens last an hour. One that is half as old is not used any more, so that none runs out on the way.
const FRESH: SignedDuration = SignedDuration::from_mins(30);

/// It has no `Debug`, because it opens the account.
struct Token {
    text: String,
    since: Timestamp,
    /// Google's own ID of the account, once it was asked for. It never changes, unlike a mail address.
    owner: Option<String>,
    /// Google has said that it came through the person's own client and has every right.
    is_certain: bool,
}

/// What a login is wanted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Whatever can wait until Google has said through which client the login came.
    Work,
    /// An end, and the looks that one needs.
    End,
}

pub(crate) struct Login {
    pub(crate) profile: String,
    pub(crate) client_file: Option<PathBuf>,
    pub(crate) programs: Programs,
    manners: Manners,
    token: std::sync::Mutex<Option<Token>>,
    /// Held while somebody asks for a new token, so that several at once ask only once. An end has its own, because
    /// it never waits for somebody who waits for more than it needs.
    asks_for_work: Mutex<()>,
    asks_for_an_end: Mutex<()>,
    pub(crate) project: OnceCell<String>,
    /// The person's home folder, once it was looked up.
    pub(crate) home: Option<PathBuf>,
}

impl Login {
    pub(crate) fn new(
        profile: String,
        client_file: Option<PathBuf>,
        programs: Programs,
        manners: Manners,
    ) -> Self {
        Self {
            profile,
            client_file,
            programs,
            manners,
            token: std::sync::Mutex::new(None),
            asks_for_work: Mutex::new(()),
            asks_for_an_end: Mutex::new(()),
            project: OnceCell::new(),
            home: env::home_dir().filter(|home| home.is_absolute()),
        }
    }

    /// gcloud's folder for this profile. `None` is the one that gcloud uses by itself.
    pub(crate) fn folder(&self) -> Result<Option<PathBuf>, Failure> {
        if self.profile == USUAL {
            return Ok(None);
        }
        let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        if self.profile.is_empty() || !self.profile.bytes().all(is_plain) {
            let why = format!(
                "The profile {:?} of the Google Colab account is no name",
                self.profile
            );
            return Err(Failure::new(FailureKind::NotSetUp, why).with_fix(
                "Use letters, digits and dashes for `profile` in config.toml, such as colab",
            ));
        }
        let home = self.home.as_ref().ok_or_else(|| {
            let why = "Nobody could tell where the home folder is, so gcloud's folder is not known";
            Failure::new(FailureKind::NotSetUp, why).with_fix("Set HOME, then try again")
        })?;
        let name = format!("gcloud-{}", self.profile);
        Ok(Some(home.join(".config").join(name)))
    }

    pub(crate) fn gcloud(&self) -> Result<PathBuf, Failure> {
        place(self.programs.gcloud.as_deref(), "gcloud").ok_or_else(|| {
            let why = "gcloud, Google's own program that holds the login, is not on this computer";
            Failure::new(FailureKind::NoLogin, why).with_fix(
                "Install it as https://cloud.google.com/sdk/docs/install says, then sign in",
            )
        })
    }

    /// The token of right now. With `old`, the one that Google has just refused, another one is asked for.
    /// Each new one is looked at before it is used for anything.
    pub(crate) async fn token(
        &self,
        client: &Client,
        clock: &dyn Clock,
        purpose: Purpose,
        old: Option<&str>,
    ) -> Result<String, Failure> {
        if let Some(text) = self.good(clock.now(), purpose, old) {
            return Ok(text);
        }
        let _asks = match purpose {
            Purpose::Work => self.asks_for_work.lock().await,
            Purpose::End => self.asks_for_an_end.lock().await,
        };
        let now = clock.now();
        if let Some(text) = self.good(now, purpose, old) {
            return Ok(text);
        }
        let (own, text) = self.ask().await?;
        let looked = self
            .came_through(&own, client, clock, &text, purpose)
            .await
            .inspect_err(|why| {
                // After a clear no nothing from before counts. Somebody may have signed in as another person.
                if why.kind != FailureKind::Unreachable {
                    *self.kept() = None;
                }
            });
        *self.kept() = Some(Token {
            is_certain: looked?,
            text: text.clone(),
            since: now,
            owner: None,
        });
        Ok(text)
    }

    /// Google said that there were too many requests with this login. Nobody knows its limit, so there is no count that
    /// could be told too, and nothing waits before it is sent.
    pub(crate) async fn too_many(&self, clock: &dyn Clock) {
        self.manners.refused(clock, EVERYWHERE, None).await;
    }

    /// Google does not take this token any more, so the next question asks for another one.
    pub(crate) fn forget(&self, text: &str) {
        self.kept().take_if(|token| token.text == text);
    }

    fn kept(&self) -> MutexGuard<'_, Option<Token>> {
        self.token.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The token that is there already, when it is good for this.
    fn good(&self, now: Timestamp, purpose: Purpose, old: Option<&str>) -> Option<String> {
        let kept = self.kept();
        let token = kept.as_ref()?;
        let is_good = now.duration_since(token.since).abs() < FRESH
            && old != Some(token.text.as_str())
            && (token.is_certain || purpose == Purpose::End);
        is_good.then(|| token.text.clone())
    }

    /// Whose token this is, when somebody has asked that for it already.
    pub(crate) fn owner(&self) -> Option<String> {
        self.kept().as_ref().and_then(|token| token.owner.clone())
    }

    /// Keeps whose token it is, as long as it is still that token.
    pub(crate) fn belongs_to(&self, text: &str, owner: String) {
        if let Some(token) = self.kept().as_mut().filter(|token| token.text == text) {
            token.owner = Some(owner);
        }
    }

    /// The person's own client, and a token that nobody has looked at yet.
    async fn ask(&self) -> Result<(String, String), Failure> {
        let gcloud = self.gcloud()?;
        let folder = self.folder()?;
        // Without a client of the person's own, whatever login is there came through the client of gcloud, and
        // nobody at Google has said that another program may use that one.
        if let Some(lacks) = self.lacks_client() {
            return Err(lacks);
        }
        let own = self.own_client()?;
        let words = [
            "auth",
            "application-default",
            "print-access-token",
            "--quiet",
        ];
        let printed = run(&gcloud, &words, folder.as_deref(), LIMIT).await?;
        if !printed.is_good {
            return Err(self.no_token(&printed.error));
        }
        // More than one word is a message and no token. Only its length may be told.
        let text = printed.out.trim();
        let is_token = text.len() >= 20 && text.bytes().all(|byte| byte.is_ascii_graphic());
        if !is_token {
            let why = format!(
                "gcloud printed {} letters that are no token of a login",
                text.chars().count()
            );
            return Err(Failure::new(FailureKind::NoLogin, why).with_fix(self.how_to_log_in()));
        }
        Ok((own, text.to_owned()))
    }

    fn no_token(&self, error: &str) -> Failure {
        let small = error.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| small.contains(word));
        let (kind, why) = if has(&[
            "invalid_grant",
            "expired",
            "revoked",
            "reauthentication",
            "refreshing your current auth tokens",
        ]) {
            let why = "The Google login has run out. In Testing, Google ends the login of an own client after \
                       7 days";
            (FailureKind::LoginExpired, why)
        } else if has(&[
            "credentials were not found",
            "could not automatically determine",
            "do not currently have",
            "no credentials",
        ]) {
            (
                FailureKind::NoLogin,
                "Nobody has signed in to Google for this account yet",
            )
        } else {
            (FailureKind::Unreachable, "gcloud gave no token")
        };
        let failure = Failure::new(kind, format!("{why}. gcloud says: {}", short(error)));
        failure.with_fix(self.how_to_log_in())
    }

    /// The project that the requests count against. It is read once, because each look starts gcloud.
    pub(crate) async fn project(&self) -> Result<String, Failure> {
        let project = self.project.get_or_try_init(async || {
            let gcloud = self.gcloud()?;
            let folder = self.folder()?;
            let words = ["config", "list", "--format=json", "--quiet"];
            let printed = run(&gcloud, &words, folder.as_deref(), LIMIT).await?;
            if !printed.is_good {
                let why = format!(
                    "gcloud did not say which project it uses: {}",
                    short(&printed.error)
                );
                return Err(
                    Failure::new(FailureKind::Unreachable, why).with_fix(self.how_to_set_up())
                );
            }
            let settings: Value = serde_json::from_str(&printed.out).map_err(|why| {
                let why = format!("gcloud's settings cannot be read: {why}");
                Failure::new(FailureKind::Unreachable, why).with_fix(self.how_to_set_up())
            })?;
            let project = settings.pointer("/core/project").and_then(Value::as_str);
            // It goes into a header of each request.
            let is_name = |name: &&str| {
                let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-.:_".contains(&byte);
                !name.is_empty() && name.len() <= 100 && name.bytes().all(plain)
            };
            let project = project.filter(is_name).ok_or_else(|| {
                let why =
                    "Google counts each request against a project, and gcloud's settings name none";
                Failure::new(FailureKind::NotSetUp, why).with_fix(self.how_to_set_up())
            })?;
            Ok(project.to_owned())
        });
        project.await.cloned()
    }
}
