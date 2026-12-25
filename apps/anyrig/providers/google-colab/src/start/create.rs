//! The one request that makes a session, followed until it is certain what became of it or five minutes are over.
//! It is never sent twice, because each one counts against the account and can cost units.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{
    google::call::{Again, Call, Caller},
    google::refused::{Refused, What, failed_start, unreadable},
    google::runtime::{Runtime, Spec},
};

const CREATE: &str = "runtimes.create";
/// How long Google may work on a start. After that nobody waits for it any more.
pub(crate) const LONG: SignedDuration = SignedDuration::from_mins(5);
/// How long Google holds one question back until the start has ended.
const HOLD: &str = "45s";
const BETWEEN: SignedDuration = SignedDuration::from_secs(3);
/// The pauses before a session is looked for when the answer to its start was lost: 5, 15 and 30 seconds after
/// the request, and then every 30 seconds.
const LOOKS: [i64; 3] = [5, 10, 15];
const LOOK: i64 = 30;

impl Caller {
    /// The one request of a start, and what became of it.
    pub(crate) async fn create(
        &self,
        id: &str,
        request: &str,
        spec: &Spec,
        asked_at: Timestamp,
    ) -> Result<Runtime, Refused> {
        let path = format!("/v1beta/runtimes?runtimeId={id}&requestId={request}");
        let body = json!({ "runtimeSpec": spec });
        let asked = self
            .colab(&Call {
                name: CREATE,
                method: "POST",
                path: &path,
                body: Some(&body),
                again: Again::Never,
                is_start: true,
            })
            .await;
        let ended = match asked {
            Ok(operation) => self.followed(operation, asked_at).await,
            Err(refused) => Err(refused),
        };
        match ended {
            Ok(runtime) if runtime.id == id => Ok(runtime),
            Ok(_) => {
                let refused = unreadable(CREATE, "it is about another session");
                self.search(id, asked_at, refused).await
            }
            // The ID comes from our record, so a session that has it already is ours.
            Err(refused) if refused.what == What::Exists || refused.failure.may_have_happened() => {
                self.search(id, asked_at, refused).await
            }
            Err(refused) => Err(refused),
        }
    }

    /// Follows Google's work on the start until it has ended.
    async fn followed(
        &self,
        mut operation: Value,
        asked_at: Timestamp,
    ) -> Result<Runtime, Refused> {
        loop {
            if operation.get("done").and_then(Value::as_bool) == Some(true) {
                if let Some(error) = operation.get("error") {
                    return Err(failed_start(CREATE, error));
                }
                let made = operation.get("response");
                let made = made.ok_or_else(|| unreadable(CREATE, "it ended without a session"))?;
                return Runtime::read(CREATE, made);
            }
            if self.clock.now().duration_since(asked_at) >= LONG {
                return Err(unreadable(
                    CREATE,
                    "Google still works on it after 5 minutes",
                ));
            }
            let name = operation.get("name").and_then(Value::as_str);
            let is_name = |name: &&str| {
                let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_./".contains(&byte);
                name.starts_with("operations/") && !name.contains("..") && name.bytes().all(plain)
            };
            let name = name.filter(is_name);
            let name = name.ok_or_else(|| unreadable(CREATE, "its operation has no name"))?;
            let path = format!("/v1/{name}:wait?timeout={HOLD}");
            let said = self.read("operations.wait", &path).await;
            // The start itself was taken. That this question went wrong says nothing about it.
            operation = said.map_err(|refused| Refused {
                failure: Failure::new(FailureKind::NoAnswer, refused.failure.message),
                what: What::Busy,
            })?;
            if operation.get("done").and_then(Value::as_bool) != Some(true) {
                self.clock.sleep(BETWEEN).await;
            }
        }
    }

    /// Looks for a session whose start got no clear answer. That it is not there yet says nothing.
    async fn search(
        &self,
        id: &str,
        asked_at: Timestamp,
        why: Refused,
    ) -> Result<Runtime, Refused> {
        for pause in LOOKS.into_iter().chain(std::iter::repeat(LOOK)) {
            self.clock.sleep(SignedDuration::from_secs(pause)).await;
            if let Ok(Some(runtime)) = self.runtime(id).await {
                return Ok(runtime);
            }
            if self.clock.now().duration_since(asked_at) >= LONG {
                break;
            }
        }
        let why = format!(
            "Google did not say whether session {id} started, and does not show it: {}",
            why.failure.message
        );
        let failure = Failure::new(FailureKind::NoAnswer, why);
        Err(failure
            .with_fix(
                "It may still start. anyrig looks for it again with each command, and its units stay reserved",
            )
            .into())
    }
}
