//! What Azure refuses, sorted by what may be concluded from it.

use anyrig_http::Answer;
use anyrig_provider_contract::{Failure, FailureKind};
use serde_json::Value;

/// More of Azure's own words than this helps nobody.
const MOST: usize = 600;
/// How deep a reason may lie. Azure puts the answer of one service as a text into that of the next one.
const DEEP: usize = 8;

/// An answer that is no yes, or none at all.
#[derive(Debug)]
pub(crate) struct Refused {
    /// 0 without an answer.
    pub(crate) status: u16,
    /// Every code of the answer, the deepest one first.
    pub(crate) codes: Vec<String>,
    pub(crate) failure: Failure,
}

impl Refused {
    pub(crate) fn none(kind: FailureKind, message: impl Into<String>) -> Self {
        Self {
            status: 0,
            codes: Vec::new(),
            failure: Failure::new(kind, message),
        }
    }

    /// Whether Azure says that exactly this kind of thing is not there. The status alone would also be the
    /// answer to a wrong address or to a login that sees nothing.
    pub(crate) fn is_missing(&self, codes: &[&str]) -> bool {
        self.status == 404 && self.has(codes)
    }

    pub(crate) fn has(&self, codes: &[&str]) -> bool {
        self.codes
            .iter()
            .any(|code| codes.iter().any(|known| known.eq_ignore_ascii_case(code)))
    }

    pub(crate) fn read(what: &str, answer: &Answer) -> Self {
        let mut found = Vec::new();
        match answer.json::<Value>() {
            Ok(body) => reasons(&body, 0, &mut found),
            // Storage answers in XML, and says the code beside it too.
            Err(_) => found.extend(
                answer
                    .header("x-ms-error-code")
                    .map(|code| (code.to_owned(), String::new())),
            ),
        }
        found.reverse();
        let refusal = |kind, why: &str| {
            let id = answer.header("x-ms-request-id").unwrap_or("not given");
            let message = format!("Azure did not {what}: {why} (request {})", short(id));
            Failure::new(kind, message)
        };
        let sorted = found
            .iter()
            .find_map(|(code, message)| kind(code, message).map(|kind| (kind, code, message)));
        let failure = match (sorted, found.first()) {
            (Some((kind, code, message)), _) => {
                let failure = refusal(kind, &said(code, message));
                match fix(code) {
                    Some(fix) => failure.with_fix(fix),
                    None => failure,
                }
            }
            (None, first) => {
                let why = first.map_or_else(
                    || format!("it answered {}", answer.status),
                    |(code, message)| said(code, message),
                );
                refusal(by_status(answer.status), &why)
            }
        };
        Self {
            status: answer.status,
            codes: found.into_iter().map(|(code, _)| code).collect(),
            failure,
        }
    }

    /// The reason in the `error` of work that Azure had accepted and that failed later.
    pub(crate) fn later(what: &str, error: &Value) -> Self {
        let mut found = Vec::new();
        reasons(error, 0, &mut found);
        found.reverse();
        let sorted = found
            .iter()
            .find_map(|(code, message)| kind(code, message).map(|kind| (kind, code, message)));
        let (kind, why, fix) = match (sorted, found.first()) {
            (Some((kind, code, message)), _) => (kind, said(code, message), fix(code)),
            // Azure said no for certain, only not in a word that is known here.
            (None, Some((code, message))) => (FailureKind::Unsupported, said(code, message), None),
            (None, None) => (
                FailureKind::Unsupported,
                "it gave no reason".to_owned(),
                None,
            ),
        };
        let fix = fix.unwrap_or("Read what Azure said, then try again or choose another type");
        Self {
            status: 200,
            codes: found.into_iter().map(|(code, _)| code).collect(),
            failure: Failure::new(kind, format!("Azure did not {what}: {why}")).with_fix(fix),
        }
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

/// An answer that was read as something else than it is. Nothing may be concluded from it.
pub(crate) fn unreadable(what: &str, why: &str) -> Refused {
    let message = format!("Azure's answer cannot be read ({what}): {why}");
    Refused::none(FailureKind::NoAnswer, message)
}

fn said(code: &str, message: &str) -> String {
    match short(message) {
        message if message.is_empty() => short(code),
        message => format!("{}: {message}", short(code)),
    }
}

/// One line without anything that a terminal would act on.
pub(crate) fn short(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    let line = words.join(" ");
    line.chars()
        .filter(|letter| !letter.is_control())
        .take(MOST)
        .collect()
}

/// Every code with its message, the outer one first.
fn reasons(value: &Value, depth: usize, found: &mut Vec<(String, String)>) {
    if depth > DEEP {
        return;
    }
    if let Some(inner) = value.get("error") {
        return reasons(inner, depth + 1, found);
    }
    let text = |name: &str| value.get(name).and_then(Value::as_str);
    let message = text("message").unwrap_or_default();
    let inside = message
        .find('{')
        .and_then(|at| serde_json::from_str::<Value>(&message[at..]).ok());
    if let Some(code) = text("code") {
        let message = if inside.is_some() { "" } else { message };
        found.push((code.to_owned(), message.to_owned()));
    }
    for name in ["details", "errors"] {
        for detail in value
            .get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            reasons(detail, depth + 1, found);
        }
    }
    if let Some(inside) = inside {
        reasons(&inside, depth + 1, found);
    }
}

/// `None` for a code that is not known here. It is never guessed, because after a change such an answer has
/// to count as "it may have happened".
fn kind(code: &str, message: &str) -> Option<FailureKind> {
    let is_about_quota = || message.to_ascii_lowercase().contains("quota");
    Some(match code {
        "SkuNotAvailable"
        | "AllocationFailed"
        | "ZonalAllocationFailed"
        | "OverconstrainedAllocationRequest"
        | "OverconstrainedZonalAllocationRequest" => FailureKind::NoCapacity,
        "QuotaExceeded"
        | "ResourceQuotaExceeded"
        | "PublicIPCountLimitReached"
        | "PublicIpCountLimitReached" => FailureKind::QuotaFull,
        "OperationNotAllowed" if is_about_quota() => FailureKind::QuotaFull,
        "AuthorizationFailed"
        | "LinkedAuthorizationFailed"
        | "ScopeLocked"
        | "RequestDisallowedByPolicy"
        | "RBACAccessDenied"
        | "AuthorizationPermissionMismatch"
        | "AuthorizationFailure"
        | "DENIED" => FailureKind::NotAllowed,
        "MissingSubscriptionRegistration"
        | "NoRegisteredProviderFound"
        | "ReadOnlyDisabledSubscription"
        | "AzureSpotFeatureNotEnabledForSubscription" => FailureKind::NotSetUp,
        "SubscriptionNotFound" => FailureKind::NoLogin,
        "ExpiredAuthenticationToken" | "InvalidAuthenticationToken" => FailureKind::LoginExpired,
        "LocationNotAvailableForResourceType"
        | "InvalidLocation"
        | "LocationNotAvailableForResourceGroup"
        | "AzureSpotIsNotSupportedForThisVMSize" => FailureKind::WrongRegion,
        "TooManyRequests" | "SubscriptionRequestsThrottled" | "OperationNotAllowedThrottled" => {
            FailureKind::RateLimited
        }
        _ => return None,
    })
}

fn by_status(status: u16) -> FailureKind {
    match status {
        401 => FailureKind::LoginExpired,
        403 => FailureKind::NotAllowed,
        429 => FailureKind::RateLimited,
        _ => FailureKind::NoAnswer,
    }
}

fn fix(code: &str) -> Option<&'static str> {
    Some(match code {
        "ScopeLocked" => {
            "Take the lock that is named there off in the Azure portal, then try again. anyrig never does that"
        }
        "MissingSubscriptionRegistration" | "NoRegisteredProviderFound" => {
            "Switch the service that is named there on: az provider register --namespace <name>. It takes a few \
             minutes"
        }
        "AzureSpotIsNotSupportedForThisVMSize" => {
            "This size has no Spot. Start it on demand, or choose another size"
        }
        "AzureSpotFeatureNotEnabledForSubscription" => {
            "This subscription may not use Spot. Start the server on demand"
        }
        "AuthorizationPermissionMismatch" => {
            "Give the login the role Storage Blob Data Contributor on the storage account. Being the owner of the \
             subscription is not enough for its files"
        }
        "SubscriptionNotFound" => {
            "Look which subscriptions this login has: az account list --output table"
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::names::without_names;
    use anyrig_types::cause::Refusal;
    use serde_json::json;

    use super::*;

    fn answer(status: u16, body: &Value) -> Answer {
        Answer {
            status,
            date: None,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        }
    }

    #[test]
    fn the_reason_is_found_however_deep_it_lies() {
        let inner = json!({ "error": { "code": "SkuNotAvailable", "message": "not here" } });
        let body = json!({ "error": { "code": "DeploymentFailed", "message": "look below", "details": [
            { "code": "Conflict", "message": inner.to_string() }
        ] } });
        let refused = Refused::read("start the server", &answer(409, &body));
        assert_eq!(refused.failure.kind, FailureKind::NoCapacity);
        assert_eq!(
            refused.codes,
            ["SkuNotAvailable", "Conflict", "DeploymentFailed"]
        );
        let later = Refused::later("start the server", &body);
        assert_eq!(later.failure.kind, FailureKind::NoCapacity);
    }

    #[test]
    fn an_unknown_word_after_a_change_counts_as_may_have_happened() {
        let body = json!({ "error": { "code": "SomethingNew", "message": "?" } });
        let refused = Refused::read("start the server", &answer(409, &body));
        assert!(refused.failure.may_have_happened());
        let body = json!({ "error": { "code": "OperationNotAllowed", "message": "exceeding approved Quota" } });
        let refused = Refused::read("start the server", &answer(409, &body));
        assert_eq!(refused.failure.kind, FailureKind::QuotaFull);
    }

    #[test]
    fn only_azures_own_word_says_that_something_is_missing() {
        let body = json!({ "error": { "code": "SubscriptionNotFound", "message": "" } });
        let refused = Refused::read("look", &answer(404, &body));
        assert!(!refused.is_missing(&["ResourceGroupNotFound"]));
        let body = json!({ "error": { "code": "ResourceGroupNotFound", "message": "" } });
        assert!(Refused::read("look", &answer(404, &body)).is_missing(&["ResourceGroupNotFound"]));
        assert!(!Refused::read("look", &answer(403, &body)).is_missing(&["ResourceGroupNotFound"]));
    }

    /// It is kept beside the price list, and whose account it is has no business there.
    #[test]
    fn a_kept_refusal_names_nobody() {
        let message = "The client 'ada@example.com' with object id '9b2e4a70-1c3d-4e5f-8a9b-0c1d2e3f4a5b' may not do \
                       it over scope '/subscriptions/9b2e4a70-1c3d-4e5f-8a9b-0c1d2e3f4a5b/resourceGroups/loomgroup'";
        let body = json!({ "error": { "code": "AuthorizationFailed", "message": message } });
        let failure = Refused::read("list the sizes", &answer(403, &body)).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["ada@", "loomgroup", "9b2e4a70"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }

    /// The name of a storage account is a part of every address of its files.
    #[test]
    fn a_kept_refusal_of_a_bucket_names_no_storage_account() {
        let message = "The resource https://loomstore.blob.core.windows.net/films of storage account 'loomstore' \
                       does not allow it";
        let body = json!({ "error": { "code": "AuthorizationFailure", "message": message } });
        let failure = Refused::read("list the files", &answer(403, &body)).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["loomstore", "films"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
