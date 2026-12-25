//! A token that opens one object and nothing else.
//!
//! Google cuts a person's token down to a part of what it opens, and the smaller one ends when the person's own
//! does. Only such a one ever goes to a server.

use anyrig_provider_contract::{Failure, FailureKind, Link, Way};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::{
    GoogleCloud,
    call::{
        COMPUTE, Caller, READS,
        refused::{Refused, unreadable},
        words::encoded,
    },
    kept::bucket::{STORAGE, checked},
};

const OVER_HERE: &str = "Copy the file over this computer and not from the server itself";
/// Below this a new token of the person is taken first, because the link ends together with it.
const SHORT: SignedDuration = SignedDuration::from_mins(10);

struct Narrow {
    token: String,
    until: Timestamp,
}

impl GoogleCloud {
    pub(crate) async fn narrow_link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let bucket = checked(bucket)?;
        let object = object_path(key)?;
        let narrow = self.caller.narrow(bucket, key, way, until).await?;
        Ok(Link {
            url: format!("https://{STORAGE}/{bucket}/{object}"),
            headers: vec![(
                "authorization".to_owned(),
                format!("Bearer {}", narrow.token),
            )],
            until: narrow.until,
        })
    }
}

/// The key of an object in an address, where its slashes stay.
pub(crate) fn object_path(key: &str) -> Result<String, Failure> {
    let has_a_step = key.split('/').any(|part| part == "." || part == "..");
    if key.is_empty() || key.len() > 1024 || has_a_step || key.chars().any(char::is_control) {
        let why = format!("{key:?} is no name for a file in a bucket");
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    let parts: Vec<String> = key.split('/').map(encoded).collect();
    Ok(parts.join("/"))
}

/// A text inside an expression, between single quotes.
fn quoted(text: &str) -> String {
    text.replace('\\', r"\\").replace('\'', r"\'")
}

impl Caller {
    async fn narrow(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Narrow, Failure> {
        let mut token = self.login.token().await?;
        let mut ends = self.ends(&token).await?;
        // One that is about to end is changed for a new one, once.
        if ends < until && ends.duration_since(self.clock.now()) < SHORT {
            self.login.forget(&token).await;
            token = self.login.token().await?;
            ends = self.ends(&token).await?;
        }
        let role = match way {
            Way::Get => "inRole:roles/storage.objectViewer",
            // It can write a new object, and neither read nor delete one.
            Way::Put => "inRole:roles/storage.objectCreator",
        };
        let object = format!("projects/_/buckets/{bucket}/objects/{}", quoted(key));
        let boundary = json!({"accessBoundary": {"accessBoundaryRules": [{
            "availableResource": format!("//{STORAGE}/projects/_/buckets/{bucket}"),
            "availablePermissions": [role],
            "availabilityCondition": {"expression": format!("resource.name == '{object}'")},
        }]}});
        let what = "a token for one file";
        let body = json!({
            "grantType": "urn:ietf:params:oauth:grant-type:token-exchange",
            "subjectTokenType": "urn:ietf:params:oauth:token-type:access_token",
            "requestedTokenType": "urn:ietf:params:oauth:token-type:access_token",
            "subjectToken": token,
            // Google wants this one as a text and not as a part of the whole.
            "options": boundary.to_string(),
        });
        let body = ("application/json", body.to_string());
        let said = self
            .without_repeat("sts.googleapis.com", "/v1/token", what, body)
            .await?;
        let narrow = said["access_token"].as_str().filter(|narrow| {
            // The person's own token must never go out as if it were the small one.
            !narrow.is_empty() && *narrow != token && narrow.bytes().all(|b| b.is_ascii_graphic())
        });
        let narrow = narrow.ok_or_else(|| unreadable(what, "it holds no smaller token"))?;
        self.opens_nothing_else(narrow).await?;
        Ok(Narrow {
            token: narrow.to_owned(),
            until: ends,
        })
    }

    /// The small token is tried on the project itself, where it has to be refused. A mistake in how it was asked
    /// for would otherwise give a server everything that the person can do.
    async fn opens_nothing_else(&self, narrow: &str) -> Result<(), Failure> {
        let project = self.login.project().await?;
        let request = anyrig_http::Request {
            method: "GET",
            host: COMPUTE.to_owned(),
            path: format!("/compute/v1/projects/{project}"),
            headers: vec![("authorization", format!("Bearer {narrow}"))],
            body: Vec::new(),
        };
        let answer = self.client.send(request);
        let answer = self.politely(Some(&READS), answer).await;
        let answer = answer.map_err(|lost| Refused::from(lost).failure)?;
        if matches!(answer.status, 401 | 403) {
            return Ok(());
        }
        let why = format!(
            "Google does not show that the token for one file opens nothing else: it answered with status {}",
            answer.status
        );
        Err(Failure::new(FailureKind::Unsupported, why).with_fix(OVER_HERE))
    }

    /// When a token ends, by Google. gcloud does not say it.
    async fn ends(&self, token: &str) -> Result<Timestamp, Failure> {
        let what = "the end of a token";
        let form = "application/x-www-form-urlencoded";
        let body = (form, format!("access_token={}", encoded(token)));
        let now = self.clock.now();
        let said = self
            .without_repeat("oauth2.googleapis.com", "/tokeninfo", what, body)
            .await?;
        let seconds = crate::server::image::number(&said["expires_in"]);
        let seconds = seconds.and_then(|seconds| i64::try_from(seconds).ok());
        let seconds = seconds
            .filter(|seconds| (1..=43_200).contains(seconds))
            .ok_or_else(|| unreadable(what, "it names no time"))?;
        Ok(now + SignedDuration::from_secs(seconds))
    }

    /// A question that carries a token in its body and not in its head. Its refusal is not repeated word by
    /// word, because the token could stand in it.
    async fn without_repeat(
        &self,
        host: &str,
        path: &str,
        what: &str,
        (kind, body): (&str, String),
    ) -> Result<Value, Failure> {
        let request = anyrig_http::Request {
            method: "POST",
            host: host.to_owned(),
            path: path.to_owned(),
            headers: vec![("content-type", kind.to_owned())],
            body: body.into_bytes(),
        };
        let answer = self.client.send(request);
        let answer = self.politely(None, answer).await;
        let answer = answer.map_err(|lost| Refused::from(lost).failure)?;
        if !answer.is_good() {
            let why = format!("Google refused {what}, with status {}", answer.status);
            return Err(Failure::new(FailureKind::NotAllowed, why).with_fix(OVER_HERE));
        }
        answer
            .json()
            .map_err(|_| unreadable(what, "it is no JSON").into())
    }
}
