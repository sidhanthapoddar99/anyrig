//! One kernel of a session by its ID: the requests that start it, interrupt it and remove it.

use std::time::Duration;

use anyrig_provider_contract::{Failure, FailureKind};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout};

use super::session::{Ask, SHORT, Session, unexpected};

/// Nobody waits longer than this for a kernel that is not needed any more.
const REMOVING: Duration = Duration::from_secs(10);

/// A new kernel, asked for again until `until` while the session does not take requests yet. `is_stopped` ends
/// the waiting early, and the answer is `None` then.
///
/// A kernel whose answer got lost stays until the session ends, because nobody knows its ID. It runs nothing.
pub(super) async fn start(
    session: &Session,
    until: Instant,
    is_stopped: impl Fn() -> bool,
) -> Result<Option<String>, Failure> {
    let ask = Ask::new("POST", "/api/kernels").with_json(&json!({ "name": "python3" }));
    let mut pause = SHORT;
    while !is_stopped() {
        // Without an address no waiting helps.
        session.address().await?;
        let failure = match session.ask(&ask).await {
            Ok(answer) if answer.is_good() => return id_in(&answer.body).map(Some),
            // The server in front of a session says so until the session is there.
            Ok(answer) if matches!(answer.status, 502..=504) => {
                unexpected("start an interpreter", &answer)
            }
            Ok(answer) => return Err(unexpected("start an interpreter", &answer)),
            Err(failure) if failure.kind == FailureKind::Unreachable => failure,
            Err(failure) => return Err(failure),
        };
        if Instant::now() + pause >= until {
            return Err(failure);
        }
        // Google is asked only once, because the answer costs one of the requests that it counts.
        if pause == SHORT {
            session.is_still_there().await?;
        }
        sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(8));
    }
    Ok(None)
}

/// The ID goes into paths, so it may hold nothing else than an ID.
pub(super) fn is_id(text: &str) -> bool {
    let letters = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    (1..=64).contains(&text.len()) && text.bytes().all(letters)
}

fn id_in(body: &[u8]) -> Result<String, Failure> {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let id = answer["id"].as_str().filter(|id| is_id(id));
    id.map(str::to_owned).ok_or_else(|| {
        let why = "The Colab session started an interpreter without a name that can be read";
        Failure::new(FailureKind::NoAnswer, why)
    })
}

pub(super) async fn interrupt(session: &Session, kernel: &str) -> Result<(), Failure> {
    let ask = Ask::new("POST", format!("/api/kernels/{kernel}/interrupt"));
    let answer = session.ask(&ask).await?;
    // Without the kernel nothing runs in it any more.
    if answer.is_good() || answer.status == 404 {
        Ok(())
    } else {
        Err(unexpected("stop the code", &answer))
    }
}

/// True when the kernel is certainly gone.
pub(super) async fn remove(session: &Session, kernel: &str) -> bool {
    let ask = Ask::new("DELETE", format!("/api/kernels/{kernel}"));
    let answer = timeout(REMOVING, session.ask(&ask)).await;
    matches!(answer, Ok(Ok(answer)) if answer.is_good() || answer.status == 404)
}

/// What the session knows of a kernel that somebody else made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Other {
    Gone,
    /// Nobody is connected to it.
    Alone,
    InUse,
}

/// A kernel counts as in use unless the session says clearly that it is not.
pub(super) async fn look(session: &Session, kernel: &str) -> Other {
    let ask = Ask::new("GET", format!("/api/kernels/{kernel}"));
    let Ok(answer) = session.ask(&ask).await else {
        return Other::InUse;
    };
    let said: Value = answer.json().unwrap_or_default();
    match answer.status {
        404 => Other::Gone,
        200 if said["id"] == kernel && said["connections"] == 0 => Other::Alone,
        _ => Other::InUse,
    }
}
