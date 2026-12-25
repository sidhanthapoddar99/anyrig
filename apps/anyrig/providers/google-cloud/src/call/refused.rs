//! What it means when Google says no.

use anyrig_http::{Answer, Lost};
use anyrig_provider_contract::{Failure, FailureKind as Kind};
use serde_json::Value;

/// A request that did not go well.
pub(crate) struct Refused {
    pub(crate) failure: Failure,
    /// 0 when no answer came.
    pub(crate) status: u16,
}

impl Refused {
    /// The one thing that the request named is not there. A project that is gone says the same.
    pub(crate) const fn is_missing(&self) -> bool {
        self.status == 404
    }

    pub(crate) fn is_too_many(&self) -> bool {
        self.failure.kind == Kind::RateLimited
    }
}

impl From<Refused> for Failure {
    fn from(refused: Refused) -> Self {
        refused.failure
    }
}

impl From<Failure> for Refused {
    fn from(failure: Failure) -> Self {
        Self { failure, status: 0 }
    }
}

impl From<Lost> for Refused {
    fn from(lost: Lost) -> Self {
        match lost {
            Lost::NeverSent(why) => Failure::new(Kind::Unreachable, why),
            Lost::MaybeRead(why) => Failure::new(Kind::NoAnswer, why),
        }
        .into()
    }
}

/// An answer that is not what Google documents says nothing about what happened.
pub(crate) fn unreadable(right: &str, why: &str) -> Refused {
    let message = format!("The answer of Google to {right} cannot be read: {why}");
    Failure::new(Kind::NoAnswer, message).into()
}

/// The words that stand for a zone without room.
const FULL: [&str; 4] = [
    "ZONE_RESOURCE_POOL_EXHAUSTED",
    "ZONE_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS",
    "REGION_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS",
    "POOL_CAPACITY_INSUFFICIENT",
];

/// The refusal in this answer. `right` is what the call needs, such as `compute.instances.create`.
pub(crate) fn refused(right: &str, project: &str, answer: &Answer) -> Refused {
    let status = answer.status;
    let body: Value = answer.json().unwrap_or(Value::Null);
    let error = &body["error"];
    if let Some((code, message)) = in_xml(answer).filter(|_| !error.is_object()) {
        let kind = kind(status, &[&code], &message);
        let message = format!("{code}: {message}");
        let failure = failure(kind, right, project, &message);
        return Refused { failure, status };
    }
    if !error.is_object() && status != 404 && status != 401 {
        let mut refused = unreadable(right, &format!("it has status {status} and no error"));
        refused.status = status;
        return refused;
    }
    let mut words = Vec::new();
    for (list, name) in [("errors", "reason"), ("details", "reason")] {
        for one in error[list].as_array().into_iter().flatten() {
            words.extend(one[name].as_str());
        }
    }
    words.extend(error["status"].as_str());
    let message = error["message"].as_str().unwrap_or("it did not say why");
    let service = error["details"].as_array().into_iter().flatten();
    let service = service
        .filter_map(|one| one.pointer("/metadata/service")?.as_str())
        .next();
    let kind = kind(status, &words, message);
    let mut failure = failure(kind, right, project, message);
    if kind == Kind::NotSetUp {
        let service = service.unwrap_or("compute.googleapis.com");
        failure = failure.with_fix(format!(
            "Switch the service on: gcloud services enable {service} --project={project}"
        ));
    }
    Refused { failure, status }
}

/// The code and the message of a refusal by the part of Cloud Storage that answers in XML.
fn in_xml(answer: &Answer) -> Option<(String, String)> {
    let text = answer.text();
    let word = |name: &str| {
        let (_, rest) = text.split_once(&format!("<{name}>"))?;
        let (word, _) = rest.split_once(&format!("</{name}>"))?;
        Some(word.to_owned())
    };
    Some((word("Code")?, word("Message").unwrap_or_default()))
}

/// The refusal in an operation that ended, by its first error. `None` when it went well.
pub(crate) fn failed(right: &str, project: &str, operation: &Value) -> Option<Refused> {
    let errors = operation.pointer("/error/errors").and_then(Value::as_array);
    let first = match errors.and_then(|errors| errors.first()) {
        Some(first) => first,
        // An error in a shape that nobody documents is still one.
        None if !operation["error"].is_null() => &operation["error"],
        None => return None,
    };
    let code = first["code"].as_str().unwrap_or_default();
    let message = first["message"].as_str().unwrap_or("it did not say why");
    let status = operation["httpErrorStatusCode"].as_u64();
    let status = status.and_then(|s| u16::try_from(s).ok()).unwrap_or(400);
    // A mistake inside Google leaves open what is there now, also in an operation that has ended.
    let kind = kind(status, &[code], message);
    let message = format!("{code}: {message}");
    let failure = failure(kind, right, project, &message);
    // Google's number for it is not always there, and its word is.
    let is_there_already = code == "RESOURCE_ALREADY_EXISTS";
    let status = if is_there_already { 409 } else { status };
    Some(Refused { failure, status })
}

fn failure(kind: Kind, right: &str, project: &str, message: &str) -> Failure {
    let failure = Failure::new(kind, format!("Google refused {right}: {}", quiet(message)));
    match kind {
        Kind::NotAllowed => failure.with_fix(format!(
            "Give this login the right {right} in the project {project}. anyrig's role holds every right it \
             needs: gcloud iam roles create anyrig --project={project} --file=role.json"
        )),
        Kind::QuotaFull => failure.with_fix(quota_page(project)),
        _ => failure,
    }
}

pub(crate) fn quota_page(project: &str) -> String {
    format!(
        "Ask for more: https://console.cloud.google.com/iam-admin/quotas?project={project} . A free trial has \
         no GPU and cannot ask for one"
    )
}

fn kind(status: u16, words: &[&str], message: &str) -> Kind {
    let says = |known: &[&str]| words.iter().any(|word| known.contains(word));
    if says(&FULL) {
        return Kind::NoCapacity;
    }
    if says(&["QUOTA_EXCEEDED", "quotaExceeded"]) {
        return Kind::QuotaFull;
    }
    if says(&["accessNotConfigured", "SERVICE_DISABLED"]) {
        return Kind::NotSetUp;
    }
    if says(&[
        "rateLimitExceeded",
        "userRateLimitExceeded",
        "RATE_LIMIT_EXCEEDED",
    ]) {
        return Kind::RateLimited;
    }
    match status {
        401 => Kind::LoginExpired,
        // Some calls say only in the text that a quota is full.
        403 if message.contains("QUOTA_EXCEEDED") => Kind::QuotaFull,
        403 => Kind::NotAllowed,
        429 => Kind::RateLimited,
        404 => Kind::WrongRegion,
        500..=599 | 408 => Kind::NoAnswer,
        _ => Kind::Unsupported,
    }
}

/// Google repeats a value that it does not take. The data of a start holds the server's first key, so a message
/// about it is not passed on.
fn quiet(message: &str) -> String {
    let is_about_data = ["metadata", "user-data", "PRIVATE KEY", "ya29."];
    if is_about_data.iter().any(|word| message.contains(word)) {
        return "it does not take a value of the server's data, which is not repeated here because a key \
                stands in it"
            .to_owned();
    }
    message.chars().take(600).collect()
}

/// A question before a start that got no answer leaves nothing behind.
pub(crate) fn nothing_started(refused: impl Into<Failure>) -> Failure {
    let mut failure = refused.into();
    if failure.may_have_happened() {
        failure.kind = Kind::Unreachable;
        failure.fix = Some("Nothing was started. Try again in a few minutes".to_owned());
    }
    failure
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
        let message = "Compute Engine API has not been used in project loomworks before. ada@example.com has no \
                       right on projects/loomworks/zones/a, project number 123456789012";
        let body = json!({ "error": { "code": 403, "message": message,
            "errors": [{ "reason": "accessNotConfigured" }] } });
        let answer = |body: &Value| Answer {
            status: 403,
            date: None,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        };
        let failure = refused("compute.zones.list", "loomworks", &answer(&body)).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["loomworks", "ada@", "123456789012"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }

    /// The name of a bucket is one in all the world, so it says whose it is.
    #[test]
    fn a_kept_refusal_of_a_bucket_does_not_name_it() {
        let message = "ada@example.com does not have storage.objects.list access to the Google Cloud Storage \
                       bucket loomfilms. Permission denied on resource \
                       '//storage.googleapis.com/projects/_/buckets/loomfilms/objects/one' (or it may not exist).";
        let body = json!({ "error": { "code": 403, "message": message,
            "errors": [{ "reason": "forbidden" }] } });
        let answer = Answer {
            status: 403,
            date: None,
            headers: Vec::new(),
            body: body.to_string().into_bytes(),
        };
        let failure = refused("storage.objects.list", "loomworks", &answer).failure;
        let kept = without_names(&Refusal::from(failure));
        let text = format!("{} {}", kept.message, kept.fix);
        for name in ["loomfilms", "ada@"] {
            assert!(!text.contains(name), "{name}: {text}");
        }
    }
}
