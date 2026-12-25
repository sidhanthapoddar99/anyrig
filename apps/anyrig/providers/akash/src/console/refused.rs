//! What an answer of the Console allows anyrig to conclude.
//!
//! When it is not clear whether a change happened, it may have happened. Nothing here is ever a proof that a
//! deployment is gone.

use anyrig_http::{Answer, Lost};
use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::words::clean;
use serde::Deserialize;

use crate::console::login::Key;

/// The longest part of an answer that goes into a message.
const MOST: usize = 300;
pub(crate) const ADD_CREDITS: &str = "Add credits at console.akash.network, under Billing";

/// What was asked, because the same answer means something else after a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Question,
    Change,
}

/// A failure, with what the Console said beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    /// `None` when there was no answer at all.
    pub(crate) status: Option<u16>,
    /// The Console's own word, such as `provider_unreachable`. Empty when it gave none.
    pub(crate) code: String,
    /// How many seconds the Console asks to wait, where it says so.
    pub(crate) wait: Option<i64>,
    pub(crate) failure: Failure,
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self {
            status: None,
            code: String::new(),
            wait: None,
            failure,
        }
    }
}

#[derive(Default, Deserialize)]
struct Body {
    #[serde(default)]
    message: String,
    #[serde(default)]
    code: String,
}

pub(crate) fn refused(asked: Asked, answer: &Answer, key: Option<&Key>) -> Refused {
    let body: Body = answer.json().unwrap_or_default();
    let status = answer.status;
    let (kind, fix) = kind(asked, status, &body);
    let mut said = plain(&body.message, key);
    if said.is_empty() {
        said = format!("it answered {status}");
    }
    let failure = Failure::new(kind, format!("Akash's Console: {said}"));
    Refused {
        status: Some(status),
        code: body.code,
        wait: answer
            .header("retry-after")
            .and_then(|text| text.parse().ok()),
        failure: match fix {
            Some(fix) => failure.with_fix(fix),
            None => failure,
        },
    }
}

fn kind(asked: Asked, status: u16, body: &Body) -> (FailureKind, Option<&'static str>) {
    use FailureKind::{
        LoginExpired, NoAnswer, NotAllowed, NotSetUp, QuotaFull, RateLimited, Unreachable,
        Unsupported,
    };
    let message = body.message.to_lowercase();
    let no_money = message.contains("insufficient funds");
    // The network knows this deployment already, so an earlier try of the same start may have made it. And a
    // close that has to wait for the next settlement can work a moment later.
    let is_open = message.contains("already exists") || message.contains("cannot be settled yet");
    match (status, body.code.as_str()) {
        (400, _) if is_open && asked == Asked::Change => (NoAnswer, None),
        (401, _) => (
            LoginExpired,
            Some(
                "Make a new key at console.akash.network under Settings, API Keys, then run: akt console login",
            ),
        ),
        // Not a full quota, because only a person can put money there.
        (402, _) => (NotSetUp, Some(ADD_CREDITS)),
        (400, _) if no_money => (NotSetUp, Some(ADD_CREDITS)),
        (400, "project_required") => (NotSetUp, Some("Use a key that belongs to one project")),
        (403, "project_budget_exceeded") => (
            QuotaFull,
            Some("Raise the project's monthly budget at console.akash.network"),
        ),
        (403, _) => (NotAllowed, None),
        (400 | 422, _) => (Unsupported, None),
        (404, _) => (
            NotAllowed,
            Some("This key cannot see it. Look at console.akash.network"),
        ),
        (429, _) => (RateLimited, None),
        // Its own words for this one are that nothing was made.
        (503, "deposit_price_unavailable") => (Unreachable, Some("Try again in a minute")),
        // A transaction can still land in a later block, so any other answer to a change says nothing.
        _ if asked == Asked::Change => (NoAnswer, None),
        (500.., _) => (Unreachable, None),
        _ => (NoAnswer, None),
    }
}

pub(crate) fn lost(asked: Asked, lost: Lost) -> Refused {
    let (kind, why) = match lost {
        Lost::NeverSent(why) => (FailureKind::Unreachable, why),
        Lost::MaybeRead(why) if asked == Asked::Question => (FailureKind::Unreachable, why),
        Lost::MaybeRead(why) => (FailureKind::NoAnswer, why),
    };
    Failure::new(kind, plain(&why, None)).into()
}

/// An answer that is not what the Console's own description promises. After a change it may have happened, and
/// after a question nothing may be concluded, which is the same kind.
pub(crate) fn unreadable(what: &str, why: impl std::fmt::Display) -> Failure {
    let why = plain(&why.to_string(), None);
    Failure::new(
        FailureKind::NoAnswer,
        format!("Akash's Console answered {what} in a way that anyrig cannot read: {why}"),
    )
    .with_fix("Try again. If it stays, update anyrig: anyrig update")
}

/// Short, in one line, and without the key.
pub(crate) fn plain(text: &str, key: Option<&Key>) -> String {
    let text = key.map_or_else(|| text.to_owned(), |key| key.hide_in(text));
    let text = clean(&text);
    let text = text.trim();
    match text.char_indices().nth(MOST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::names::without_names;
    use anyrig_types::cause::Refusal;

    use super::*;

    fn answer(status: u16, code: &str, message: &str) -> Answer {
        Answer {
            status,
            date: None,
            headers: Vec::new(),
            body:
                serde_json::json!({ "error": "E", "message": message, "code": code, "type": "t" })
                    .to_string()
                    .into_bytes(),
        }
    }

    #[test]
    fn a_change_counts_as_done_unless_the_console_says_that_nothing_was_made() {
        let nothing_made = [400, 401, 402, 403, 404, 422, 429];
        for status in 400..600 {
            let failure = refused(Asked::Change, &answer(status, "", "no"), None).failure;
            let is_clear = nothing_made.contains(&status);
            assert_eq!(failure.may_have_happened(), !is_clear, "{status}");
        }
        let code = "deposit_price_unavailable";
        let failure = refused(Asked::Change, &answer(503, code, "no"), None).failure;
        assert!(!failure.may_have_happened());
        let twice = "Deployment with provided dseq and owner already exists";
        let failure = refused(Asked::Change, &answer(400, "", twice), None).failure;
        assert!(failure.may_have_happened());
    }

    #[test]
    fn each_refusal_has_its_kind() {
        use FailureKind::*;
        for (status, code, message, kind) in [
            (401, "unauthorized", "Invalid API key", LoginExpired),
            (402, "", "Not enough balance", NotSetUp),
            (400, "bad_request", "Insufficient funds", NotSetUp),
            (400, "project_required", "", NotSetUp),
            (403, "project_budget_exceeded", "", QuotaFull),
            (403, "project_forbidden", "", NotAllowed),
            (400, "validation_error", "Validation error", Unsupported),
            (404, "not_found", "", NotAllowed),
            (429, "", "", RateLimited),
            (502, "", "", Unreachable),
        ] {
            let failure = refused(Asked::Question, &answer(status, code, message), None).failure;
            assert_eq!(failure.kind, kind, "{status} {code}");
        }
    }

    #[test]
    fn a_message_is_short_and_has_no_control_characters() {
        let long = format!("a\n\u{1b}[31m{}", "b".repeat(5000));
        let failure = refused(Asked::Question, &answer(400, "", &long), None).failure;
        assert!(failure.message.chars().count() < MOST + 40);
        assert!(!failure.message.chars().any(char::is_control));
    }

    /// It is kept beside the price list, and whose account it is has no business there.
    #[test]
    fn a_kept_refusal_names_nobody() {
        let message =
            "akash1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq of ada@example.com may not ask";
        let failure = refused(Asked::Question, &answer(403, "", message), None).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["akash1qqqq", "ada@"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
