//! The login, from the Azure CLI's own command. anyrig copies, stores and renews none.

use std::{collections::BTreeMap, fmt, path::PathBuf, process::Stdio, time::Duration};

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use tokio::{process::Command, sync::Mutex, time::timeout};

use crate::refused::short;

/// `az` is a slow program that may have to renew the login over the network first.
const LIMIT: Duration = Duration::from_secs(60);
/// A token with less time than this is replaced before it is used.
const LEFT: SignedDuration = SignedDuration::from_mins(5);

/// Whom a token is for. One of these never goes to the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Audience {
    Manage,
    Storage,
}

impl Audience {
    const fn resource(self) -> &'static str {
        match self {
            Self::Manage => "https://management.azure.com/",
            Self::Storage => "https://storage.azure.com/",
        }
    }
}

/// A token, which nothing prints.
#[derive(Clone)]
pub(crate) struct Token(String);

impl Token {
    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    pub(crate) fn header(&self) -> String {
        format!("Bearer {}", self.0)
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token")
    }
}

struct Held {
    token: Token,
    until: Timestamp,
}

pub(crate) struct Login {
    /// The subscription's ID, which is all that anyrig's config knows of the login.
    pub(crate) subscription: String,
    program: Option<PathBuf>,
    held: Mutex<BTreeMap<Audience, Held>>,
}

/// What `az` answers. `expiresOn` is left out on purpose: it is a local time without a zone.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    access_token: String,
    #[serde(rename = "expires_on")]
    expires_on: i64,
    subscription: String,
}

impl Login {
    /// `program` is the path of `az`. Without one it is the `az` of this computer, and in a build for tests
    /// nothing at all.
    pub(crate) fn new(subscription: String, program: Option<PathBuf>) -> Self {
        let real = (!cfg!(any(test, feature = "only-here"))).then(|| PathBuf::from("az"));
        Self {
            subscription,
            program: program.or(real),
            held: Mutex::new(BTreeMap::new()),
        }
    }

    /// The lock is held while `az` runs, so that several requests at once ask it only once.
    pub(crate) async fn token(&self, audience: Audience, now: Timestamp) -> Result<Token, Failure> {
        let mut held = self.held.lock().await;
        if let Some(held) = held.get(&audience)
            && held.until.duration_since(now) > LEFT
        {
            return Ok(held.token.clone());
        }
        let said = self.ask(audience).await?;
        let until = Timestamp::from_second(said.expires_on)
            .map_err(|_| broken("it names no time at which the token ends"))?;
        let token = Token(said.access_token);
        let fresh = Held {
            token: token.clone(),
            until,
        };
        held.insert(audience, fresh);
        Ok(token)
    }

    /// Forgets a token that Azure did not take.
    pub(crate) async fn drop_token(&self, audience: Audience) {
        self.held.lock().await.remove(&audience);
    }

    async fn ask(&self, audience: Audience) -> Result<Said, Failure> {
        let Some(program) = &self.program else {
            let why = "This build is for tests and uses only the login program that a test names";
            return Err(Failure::new(FailureKind::NoLogin, why));
        };
        let mut command = Command::new(program);
        command
            .args(["account", "get-access-token", "--subscription"])
            .arg(&self.subscription)
            .args(["--resource", audience.resource(), "--output", "json"])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = match timeout(LIMIT, command.output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(why)) if why.kind() == std::io::ErrorKind::NotFound => {
                return Err(Failure::new(
                    FailureKind::NoLogin,
                    "The Azure CLI is not on this computer, and anyrig takes the login from it",
                )
                .with_fix(
                    "Install it, then run az login: https://learn.microsoft.com/cli/azure/install-azure-cli",
                ));
            }
            Ok(Err(why)) => {
                let why = format!("The Azure CLI could not be started: {why}");
                return Err(Failure::new(FailureKind::NoLogin, why));
            }
            Err(_) => {
                let why = "The Azure CLI gave no token within a minute";
                return Err(Failure::new(FailureKind::NoLogin, why)
                    .with_fix("Try it by hand: az account show"));
            }
        };
        if !output.status.success() {
            return Err(self.sorted(&String::from_utf8_lossy(&output.stderr)));
        }
        // What `az` printed is never passed on, because the token stands in it.
        let said: Said = serde_json::from_slice(&output.stdout)
            .map_err(|_| broken("it is not the JSON that was asked for"))?;
        if !said.subscription.eq_ignore_ascii_case(&self.subscription) {
            return Err(broken("the token is for another subscription"));
        }
        if said.access_token.is_empty() || !said.access_token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(broken("the token in it is no token"));
        }
        Ok(said)
    }

    /// What went wrong, from the words of `az`. Only its first line is passed on, because the rest can hold IDs
    /// of the person.
    fn sorted(&self, error: &str) -> Failure {
        if error.contains("az login") {
            return Failure::new(
                FailureKind::LoginExpired,
                "The login of the Azure CLI has run out, or there is none",
            )
            .with_fix(login_again(error));
        }
        let lower = error.to_ascii_lowercase();
        if lower.contains("subscription") && error.contains(&self.subscription) {
            let why = format!(
                "The Azure CLI does not know subscription {}",
                self.subscription
            );
            return Failure::new(FailureKind::NoLogin, why)
                .with_fix("Look which ones this login has: az account list --output table");
        }
        let first = error.lines().map(str::trim).find(|line| !line.is_empty());
        let first = short(first.unwrap_or("it gave no reason"));
        let first: String = first.chars().take(200).collect();
        let why = format!("The Azure CLI gave no token: {first}");
        Failure::new(FailureKind::NoLogin, why).with_fix("Try it by hand: az account show")
    }
}

/// The command with the tenant that `az` names itself, when it names one.
fn login_again(error: &str) -> String {
    let mut words = error.split_whitespace();
    let tenant = words
        .by_ref()
        .find(|word| *word == "--tenant")
        .and_then(|_| words.next())
        .map(|tenant| tenant.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|tenant| crate::group::is_uuid(tenant));
    match tenant {
        Some(tenant) => format!("Log in again: az login --tenant {tenant}"),
        None => "Log in again: az login".to_owned(),
    }
}

fn broken(why: &str) -> Failure {
    let why = format!("The answer of the Azure CLI cannot be used: {why}");
    Failure::new(FailureKind::NoLogin, why).with_fix("Try it by hand: az account show")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-0000-0000-00000000000a";

    #[test]
    fn a_login_that_ran_out_names_the_command_and_nothing_else() {
        let login = Login::new(ID.to_owned(), None);
        let failure = login.sorted(&format!(
            "ERROR: AADSTS70043: somebody@example.com\nTo re-authenticate, please run:\naz login --tenant \"{ID}\""
        ));
        assert_eq!(failure.kind, FailureKind::LoginExpired);
        assert_eq!(
            failure.fix,
            Some(format!("Log in again: az login --tenant {ID}"))
        );
        assert!(!failure.message.contains("somebody"));
        let failure = login.sorted("Please run 'az login' to setup account.");
        assert_eq!(failure.fix.as_deref(), Some("Log in again: az login"));
    }

    #[tokio::test]
    async fn a_test_never_asks_the_real_program() {
        let login = Login::new(ID.to_owned(), None);
        let failure = login.token(Audience::Manage, Timestamp::UNIX_EPOCH).await;
        assert_eq!(failure.expect_err("refused").kind, FailureKind::NoLogin);
    }

    #[test]
    fn a_token_is_never_printed() {
        assert_eq!(format!("{:?}", Token("secret".to_owned())), "Token");
    }
}
