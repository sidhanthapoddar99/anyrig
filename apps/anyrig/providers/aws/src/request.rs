//! One signed request of any kind: its method, its path, its query and its bytes, and which service takes it where.

use anyrig_http::{Answer, Request};
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};

use crate::{
    call::{Again, Caller, encoded},
    refused::{Refused, refused},
    sign::{self, Asked},
    throttle::bucket,
};

/// A request before it is signed.
pub(crate) struct Call<'a> {
    pub(crate) method: &'static str,
    pub(crate) host: String,
    /// The region and the service that the signature is for.
    pub(crate) scope: (&'a str, &'a str),
    /// Encoded, as it goes out.
    pub(crate) path: String,
    /// Not encoded. A name without a value has an empty one.
    pub(crate) query: Vec<(&'static str, String)>,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
    /// What the login needs for it, such as `s3:CreateBucket`.
    pub(crate) right: &'a str,
    /// The answers that mean it was done.
    pub(crate) good: &'static [u16],
    pub(crate) again: Again,
}

impl<'a> Call<'a> {
    /// A request to `/` without anything in it, which only an answer of 200 carries out.
    pub(crate) fn new(
        method: &'static str,
        host: String,
        scope: (&'a str, &'a str),
        right: &'a str,
    ) -> Self {
        Self {
            method,
            host,
            scope,
            path: "/".to_owned(),
            query: Vec::new(),
            headers: Vec::new(),
            body: Vec::new(),
            right,
            good: &[200],
            again: Again::WhenBusy,
        }
    }
}

/// Where a service is asked for a region, and the region that its signature names. A few services have one place
/// for all regions. A bucket has a host of its own, which is in `s3`.
pub(crate) fn host<'a>(service: &str, region: &'a str) -> (String, &'a str) {
    const FIRST: &str = "us-east-1";
    match service {
        "pricing" => (format!("api.pricing.{region}.amazonaws.com"), region),
        "ecr" => (format!("api.ecr.{region}.amazonaws.com"), region),
        "ce" | "billing" => (format!("{service}.{FIRST}.amazonaws.com"), FIRST),
        "savingsplans" => ("savingsplans.amazonaws.com".to_owned(), FIRST),
        _ => (format!("{service}.{region}.amazonaws.com"), region),
    }
}

/// A query as it is signed and sent: encoded, and sorted by its encoded names.
pub(crate) fn query(parts: &[(&str, String)]) -> String {
    let mut parts: Vec<_> = parts
        .iter()
        .map(|(name, value)| format!("{}={}", encoded(name), encoded(value)))
        .collect();
    parts.sort_unstable();
    parts.join("&")
}

/// The path of an object, whose key may have `/` in it.
pub(crate) fn path(key: &str) -> String {
    let parts: Vec<_> = key.split('/').map(encoded).collect();
    format!("/{}", parts.join("/"))
}

impl Caller {
    pub(crate) async fn send_once(&self, call: &Call<'_>) -> Result<Answer, Refused> {
        let keys = self.login.keys(&self.client, &*self.clock).await?;
        let region = call.scope.0;
        let body = std::str::from_utf8(&call.body).unwrap_or_default();
        let bucket = bucket(call.right, body);
        // Before it is signed, because a signature is good for a few minutes only.
        self.manners.before(&*self.clock, region, bucket).await;
        let query = query(&call.query);
        let asked = Asked {
            method: call.method,
            host: &call.host,
            path: &call.path,
            query: &query,
        };
        let headers = sign::signed_as(
            &keys,
            self.clock.now(),
            call.scope,
            &asked,
            call.headers.clone(),
            &call.body,
        );
        let path = if query.is_empty() {
            call.path.clone()
        } else {
            format!("{}?{query}", call.path)
        };
        let request = Request {
            method: call.method,
            host: call.host.clone(),
            path,
            headers,
            body: call.body.clone(),
        };
        let answer = self.client.send(request).await?;
        if call.good.contains(&answer.status) {
            return Ok(answer);
        }
        // Another place is never followed, because the signature is for this one. The refusal names it.
        let mut refused = refused(call.right, &answer);
        if refused.failure.kind == FailureKind::RateLimited {
            self.manners.refused(&*self.clock, region, bucket).await;
        }
        if [FailureKind::LoginExpired, FailureKind::NoLogin].contains(&refused.failure.kind) {
            let failure = refused.failure.with_fix(self.login.how_to_log_in());
            refused.failure = off_by(answer.date, self.clock.now(), failure);
        }
        Err(refused)
    }
}

/// AWS takes a wrong clock on this computer for a login that has run out.
fn off_by(date: Option<Timestamp>, now: Timestamp, failure: Failure) -> Failure {
    let off = date.map(|date| date.duration_since(now).abs());
    if off.is_none_or(|off| off < SignedDuration::from_mins(5)) {
        return failure;
    }
    Failure::new(
        failure.kind,
        format!(
            "{}. This computer's clock is wrong, which AWS refuses",
            failure.message
        ),
    )
    .with_fix("Set this computer's clock, then try again")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_service_is_asked_where_it_answers() {
        for (service, where_, region) in [
            ("ec2", "ec2.eu-west-1.amazonaws.com", "eu-west-1"),
            (
                "pricing",
                "api.pricing.eu-west-1.amazonaws.com",
                "eu-west-1",
            ),
            ("ecr", "api.ecr.eu-west-1.amazonaws.com", "eu-west-1"),
            ("ce", "ce.us-east-1.amazonaws.com", "us-east-1"),
            ("billing", "billing.us-east-1.amazonaws.com", "us-east-1"),
            ("savingsplans", "savingsplans.amazonaws.com", "us-east-1"),
        ] {
            assert_eq!(host(service, "eu-west-1"), (where_.to_owned(), region));
        }
    }

    #[test]
    fn a_query_is_sorted_and_a_name_without_a_value_keeps_its_sign() {
        let parts = [("uploads", String::new()), ("prefix", "a b/ü".to_owned())];
        assert_eq!(query(&parts), "prefix=a%20b%2F%C3%BC&uploads=");
        assert_eq!(path("a b/c+d"), "/a%20b/c%2Bd");
    }
}
