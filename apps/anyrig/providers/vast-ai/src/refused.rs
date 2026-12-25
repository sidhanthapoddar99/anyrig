//! What Vast.ai refuses, sorted by what may be concluded from it.

use anyrig_http::{Answer, Lost};
use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::words::clean;
use serde_json::Value;

/// The most that is shown of a text from there.
const LONGEST: usize = 300;

/// No good answer to one request.
#[derive(Clone, Debug)]
pub(crate) struct Refused {
    pub(crate) failure: Failure,
    /// Vast.ai says that there is no such thing, in its own words and not as the page of some server between.
    pub(crate) is_none: bool,
    /// It could not answer right now, so asking once more can help.
    pub(crate) is_busy: bool,
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            is_none: false,
            is_busy: false,
        }
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

impl From<Lost> for Refused {
    fn from(lost: Lost) -> Self {
        let (kind, why) = match lost {
            Lost::NeverSent(why) => (FailureKind::Unreachable, why),
            Lost::MaybeRead(why) => (FailureKind::NoAnswer, why),
        };
        Self {
            is_busy: kind == FailureKind::NoAnswer,
            ..Failure::new(kind, why).into()
        }
    }
}

/// An answer that is not what it should be. Nobody can tell from it what happened.
pub(crate) fn unreadable(what: &str, why: &str) -> Refused {
    let why = format!("Vast.ai answered {what} with something that cannot be read: {why}");
    Failure::new(FailureKind::NoAnswer, why).into()
}

/// What an error says of itself.
struct Said {
    /// Vast.ai's own word for it, such as `no_such_ask`.
    code: String,
    text: String,
    is_json: bool,
}

/// Vast.ai writes an error in one of several forms, and some lack a part.
fn said(answer: &Answer) -> Said {
    let body: Option<Value> = answer.json().ok().filter(Value::is_object);
    let part = |name: &str| {
        let text = body.as_ref()?.get(name)?.as_str()?;
        Some(text.to_owned())
    };
    let code = part("error").unwrap_or_default();
    let text = ["msg", "message", "detail"].into_iter().find_map(part);
    let text = match (&body, text) {
        (_, Some(text)) if code.is_empty() => text,
        (_, Some(text)) => format!("{text} ({code})"),
        (Some(_), None) if !code.is_empty() => code.clone(),
        // Another object may hold what is nobody else's business, so only its size is said.
        (Some(_), None) => "it did not say why".to_owned(),
        (None, None) => answer.text(),
    };
    let text: String = clean(text.trim()).chars().take(LONGEST).collect();
    Said {
        code,
        text: if text.is_empty() {
            "it did not say why".to_owned()
        } else {
            text
        },
        is_json: body.is_some(),
    }
}

/// The refusal of a request that needs this right.
pub(crate) fn refused(what: &str, right: &str, answer: &Answer) -> Refused {
    let said = said(answer);
    let status = answer.status;
    let is_gone_offer = said.code == "no_such_ask" || said.code == "invalid_price";
    let kind = match status {
        401 => FailureKind::LoginExpired,
        403 => FailureKind::NotAllowed,
        429 => FailureKind::RateLimited,
        200..=299 | 400..=499 if is_gone_offer => FailureKind::NoCapacity,
        // The server between gave up on it, which says nothing about Vast.ai.
        408 | 499 => FailureKind::NoAnswer,
        // A 200 that says of itself that it did not succeed.
        200..=299 | 400..=499 => FailureKind::Unsupported,
        _ => FailureKind::NoAnswer,
    };
    let message = format!("Vast.ai refused {what} with {status}: {}", said.text);
    let failure = Failure::new(kind, message);
    let failure = match kind {
        FailureKind::NotAllowed => failure.with_fix(format!(
            "Use a key that has the right {right}. One without any rights, or a key that is no key any more, is \
             refused the same way"
        )),
        FailureKind::NoCapacity => failure.with_fix("Look again: anyrig types vast-ai"),
        _ => failure,
    };
    Refused {
        failure,
        is_none: status == 404 && said.is_json,
        is_busy: status >= 500,
    }
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::names::without_names;
    use anyrig_types::cause::Refusal;

    use super::*;

    fn answer(status: u16, body: &str) -> Refused {
        let answer = Answer {
            status,
            date: None,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
        };
        refused("a start", "instance_write", &answer)
    }

    #[test]
    fn each_refusal_allows_its_own_conclusion() {
        for (status, body, kind) in [
            (401, "{}", FailureKind::LoginExpired),
            (403, "", FailureKind::NotAllowed),
            (404, r#"{"error":"no_such_ask"}"#, FailureKind::NoCapacity),
            (410, r#"{"error":"no_such_ask"}"#, FailureKind::NoCapacity),
            (400, r#"{"error":"invalid_price"}"#, FailureKind::NoCapacity),
            (400, r#"{"error":"invalid_args"}"#, FailureKind::Unsupported),
            (200, r#"{"success":false}"#, FailureKind::Unsupported),
            (429, "API requests too frequent", FailureKind::RateLimited),
            (408, "", FailureKind::NoAnswer),
            (500, "", FailureKind::NoAnswer),
            (502, "<html>", FailureKind::NoAnswer),
            (302, "", FailureKind::NoAnswer),
        ] {
            assert_eq!(answer(status, body).failure.kind, kind, "{status} {body}");
        }
    }

    /// A page of a server between that knows no such path is no word of Vast.ai about a rental.
    #[test]
    fn only_vast_itself_says_that_there_is_none() {
        assert!(answer(404, r#"{"success":false,"error":"not_found"}"#).is_none);
        assert!(!answer(404, "<html>not found</html>").is_none);
        assert!(!answer(500, r#"{"error":"not_found"}"#).is_none);
    }

    #[test]
    fn a_text_is_short_and_on_one_line() {
        let long = answer(400, &"a\u{1b}\n".repeat(400)).failure.message;
        assert!(long.len() < 400 && !long.contains(['\u{1b}', '\n']));
        // An object that is no error in a known form can hold what belongs to the person.
        let other = answer(400, r#"{"email":"a@b.c"}"#).failure.message;
        assert!(!other.contains("a@b.c"), "{other}");
    }

    /// It is kept beside the price list, and whose account it is has no business there.
    #[test]
    fn a_kept_refusal_names_nobody() {
        let body =
            r#"{"error":"no_right","msg":"user 987654321 (ada@example.com) may not search"}"#;
        let failure = answer(403, body).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["ada@", "987654321"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
