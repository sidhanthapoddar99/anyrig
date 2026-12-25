//! What it means when Google says no.

use anyrig_http::{Answer, Lost};
use anyrig_provider_contract::{Failure, FailureKind as Kind};
use anyrig_types::words::clean;
use serde_json::Value;

use crate::google::code::Code;

/// How much of Google's text a message shows.
const WORDS: usize = 300;

/// A request that did not go well.
#[derive(Debug)]
pub(crate) struct Refused {
    pub(crate) failure: Failure,
    pub(crate) what: What,
}

/// What the code around a request has to tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What {
    /// Google did not take the login.
    Login,
    /// Google itself says that there is none, in its own form. A web page with a 404 is never this.
    Missing,
    /// Something with this ID is there already.
    Exists,
    /// Google does not offer this call.
    NotOffered,
    /// No clear answer, or Google is broken for a moment.
    Busy,
    /// Google may have blocked the account, so no further start goes there.
    Block,
    /// Google has no machine of this kind, or says no without a reason. A start with this card waits a while.
    NotNow,
    /// Google refused a start for another reason, such as a limit of the account. Every start waits a while.
    Full,
    Other,
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            what: What::Other,
        }
    }
}

impl From<Lost> for Refused {
    fn from(lost: Lost) -> Self {
        match lost {
            Lost::NeverSent(why) => Failure::new(Kind::Unreachable, why).into(),
            Lost::MaybeRead(why) => Self {
                failure: Failure::new(Kind::NoAnswer, why),
                what: What::Busy,
            },
        }
    }
}

/// An answer that is not what Google documents says nothing about what happened.
pub(crate) fn unreadable(call: &str, why: &str) -> Refused {
    let message = format!("The answer of Google to {call} cannot be read: {why}");
    Failure::new(Kind::NoAnswer, message).into()
}

/// A foreign text on one line, cut, and without anything that looks like a login of Google.
pub(crate) fn short(text: &str) -> String {
    let words = clean(text);
    let words = words.split_whitespace().map(|word| {
        let is_login = ["ya29.", "1//", "GOCSPX-"]
            .iter()
            .any(|start| word.contains(start));
        if is_login { "…" } else { word }
    });
    let all = words.collect::<Vec<_>>().join(" ");
    let mut cut: String = all.chars().take(WORDS).collect();
    if cut.len() < all.len() {
        cut.push('…');
    }
    cut
}

/// An error in the form that all of Google's APIs share. It comes as the answer to a request, or inside an
/// operation that has ended.
pub(crate) struct Said {
    /// The number of the error by gRPC.
    code: Code,
    reason: Option<String>,
    message: String,
}

impl Said {
    const fn new(code: Code, message: String) -> Self {
        Self {
            code,
            reason: None,
            message,
        }
    }

    /// `None` when this is no error in Google's form.
    fn read(error: &Value) -> Option<Self> {
        let named = error.get("status").and_then(Value::as_str);
        let code = match named {
            Some(name) => Code::named(name)?,
            // Inside an operation only the number stands.
            None => Code::numbered(error.get("code")?.as_i64()?),
        };
        let details = error.get("details").and_then(Value::as_array);
        let reason = details.into_iter().flatten().find_map(|detail| {
            let kind = detail.get("@type")?.as_str()?;
            let reason = detail.get("reason")?.as_str()?;
            kind.ends_with("google.rpc.ErrorInfo")
                .then(|| reason.to_owned())
        });
        let message = error.get("message").and_then(Value::as_str);
        Some(Self {
            code,
            reason,
            message: short(message.unwrap_or_default()),
        })
    }

    /// What it means. `is_start` says that a session was asked for.
    fn refused(self, call: &str, is_start: bool) -> Refused {
        let reason = self.reason.as_deref();
        let (kind, what) = kind_of(self.code, reason, &self.message, is_start);
        // People were blocked after repeated tries, so no refused start is asked for again at once. A person who
        // had to sign in or to set something up was not refused a machine.
        let what = match what {
            What::Other | What::Missing
                if is_start && !matches!(kind, Kind::NoLogin | Kind::NotSetUp) =>
            {
                What::Full
            }
            what => what,
        };
        let word = reason.map(|reason| format!("{}: ", short(reason)));
        let word = word.unwrap_or_default();
        let message = match (what, reason) {
            (What::Block, _) => format!(
                "Google refused {call}: {word}{}. This can be a block of the account, so anyrig starts nothing \
                 more there",
                self.message
            ),
            (What::NotNow, None) => format!(
                "Google refused {call} and gave no reason ({}): no free GPU, a limit of the account, or a \
                 missing step",
                self.message
            ),
            _ => format!("Google refused {call}: {word}{}", self.message),
        };
        Refused {
            failure: Failure::new(kind, message),
            what,
        }
    }
}

/// Google's words to the people whom it blocked from Colab.
fn is_abuse(text: &str) -> bool {
    text.to_ascii_lowercase()
        .contains("suspected abusive activity")
}

fn kind_of(code: Code, reason: Option<&str>, message: &str, is_start: bool) -> (Kind, What) {
    if is_abuse(message) || reason == Some("DENYLISTED") {
        return (Kind::NotAllowed, What::Block);
    }
    match reason {
        Some("TOO_MANY_ACTIVE_RUNTIMES" | "QUOTA_EXCEEDED_USAGE_TIME") => {
            return (Kind::QuotaFull, What::Other);
        }
        Some("ACCESS_TOKEN_SCOPE_INSUFFICIENT") => return (Kind::NoLogin, What::Other),
        Some(
            "SERVICE_DISABLED"
            | "BILLING_DISABLED"
            | "CONSUMER_INVALID"
            | "USER_PROJECT_DENIED"
            | "RESOURCE_PROJECT_INVALID",
        ) => return (Kind::NotSetUp, What::Other),
        // anyrig asks only for what Google lists for this account, and one blocked person got this for all of it.
        Some("INELIGIBLE_RUNTIME_SPEC") if is_start => return (Kind::NotAllowed, What::Block),
        _ => {}
    }
    match code {
        Code::NotAllowed if message.to_ascii_lowercase().contains("quota project") => {
            (Kind::NotSetUp, What::Other)
        }
        Code::NotAllowed if is_start => (Kind::NotAllowed, What::Block),
        Code::NotAllowed => (Kind::NotAllowed, What::Other),
        Code::NoLogin => (Kind::LoginExpired, What::Login),
        Code::TooMany => (Kind::RateLimited, What::Other),
        Code::Precondition if is_start && reason.is_some() => (Kind::NoCapacity, What::NotNow),
        Code::Precondition if is_start => (Kind::NotAllowed, What::NotNow),
        Code::Precondition | Code::Wrong => (Kind::Unsupported, What::Other),
        Code::NotFound => (Kind::Unsupported, What::Missing),
        Code::AlreadyExists => (Kind::Unsupported, What::Exists),
        Code::NotOffered => (Kind::Unsupported, What::NotOffered),
        Code::Unclear => (Kind::NoAnswer, What::Busy),
    }
}

/// The refusal in this answer, whose status is not a good one.
pub(crate) fn refused(call: &str, answer: &Answer, is_start: bool) -> Refused {
    let status = answer.status;
    if status != 401 && is_abuse(&answer.text()) {
        // It counts in whatever form it comes, because one more request can only make a block worse.
        let message = short(&answer.text());
        return Said::new(Code::NotAllowed, message).refused(call, is_start);
    }
    let said = answer.json::<Value>().ok();
    let said = said.and_then(|body| Said::read(body.get("error")?));
    let Some(said) = said else {
        // Whoever wrote this, it was not this API: a proxy, or the page of a hotel's network.
        let mut refused = unreadable(
            call,
            &format!("it has status {status} and no error of Google"),
        );
        match status {
            401 => refused.what = What::Login,
            429 => {
                refused.failure.kind = Kind::RateLimited;
                if is_start {
                    refused.what = What::Full;
                }
            }
            500.. => refused.what = What::Busy,
            _ => {}
        }
        return refused;
    };
    let mut refused = said.refused(call, is_start);
    if status >= 500 && refused.what != What::NotOffered && refused.what != What::Block {
        // A start may have gone through although the server behind it failed.
        refused.failure.kind = Kind::NoAnswer;
        refused.what = What::Busy;
    }
    refused
}

/// The error with which a start ended after Google had taken the request.
pub(crate) fn failed_start(call: &str, error: &Value) -> Refused {
    match Said::read(error) {
        Some(said) => said.refused(call, true),
        None => unreadable(call, "it ended with an error that is none of Google's"),
    }
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::names::without_names;
    use anyrig_types::cause::Refusal;
    use serde_json::json;

    use super::*;

    /// It is kept beside the price list, and whose account it is has no business there.
    #[test]
    fn a_kept_refusal_names_nobody() {
        let message =
            "ada@example.com cannot use project loomworks, consumer projects/123456789012";
        let body = json!({ "error": { "status": "PERMISSION_DENIED", "message": message } });
        let answer = Answer {
            status: 403,
            date: None,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        };
        let failure = refused("a look", &answer, false).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["loomworks", "ada@", "123456789012"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
