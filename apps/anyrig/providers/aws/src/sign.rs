//! The signature under a request, version 4, and under an address that somebody without a login can use.

use std::fmt::{self, Write};

use jiff::Timestamp;
use ring::{digest, hmac};

use crate::{call::encoded, request};

/// A text that no message, log or failed test shows.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Secret(pub(crate) String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(secret)")
    }
}

/// What AWS knows a caller by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Keys {
    pub(crate) id: String,
    pub(crate) secret: Secret,
    /// Only with keys that run out.
    pub(crate) token: Option<Secret>,
}

/// What is asked, beside the headers and the body. The path and the query are encoded and sorted.
pub(crate) struct Asked<'a> {
    pub(crate) method: &'a str,
    pub(crate) host: &'a str,
    pub(crate) path: &'a str,
    pub(crate) query: &'a str,
}

/// The hash that stands for a body that nobody knows yet.
const ANY_BODY: &str = "UNSIGNED-PAYLOAD";

/// The headers that show who sends this, beside the one with the host.
///
/// S3 wants the hash of the body as a header too. Every other service takes the hash from the signature alone,
/// and wants each part of the path encoded once more.
pub(crate) fn signed_as(
    keys: &Keys,
    now: Timestamp,
    scope: (&str, &str),
    asked: &Asked<'_>,
    mut headers: Vec<(&'static str, String)>,
    body: &[u8],
) -> Vec<(&'static str, String)> {
    let time = time(now);
    let body = hash(body);
    if scope.1 == "s3" {
        headers.push(("x-amz-content-sha256", body.clone()));
    }
    headers.push(("x-amz-date", time.clone()));
    if let Some(token) = &keys.token {
        headers.push(("x-amz-security-token", token.0.clone()));
    }
    let (names, signature) = signature(keys, &time, scope, asked, &headers, &body);
    let place = place(&time, scope);
    headers.push((
        "authorization",
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{place}, SignedHeaders={names}, Signature={signature}",
            keys.id
        ),
    ));
    headers
}

/// The query of an address that does this one thing for so many seconds, for whoever has it. These headers have to
/// come with the request.
pub(crate) fn presigned(
    keys: &Keys,
    now: Timestamp,
    scope: (&str, &str),
    asked: &Asked<'_>,
    query: &[(&'static str, String)],
    headers: &[(&'static str, String)],
    seconds: i64,
) -> Secret {
    let time = time(now);
    let names = names(&with_host(headers, asked.host));
    let mut query = query.to_vec();
    query.extend([
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_owned()),
        (
            "X-Amz-Credential",
            format!("{}/{}", keys.id, place(&time, scope)),
        ),
        ("X-Amz-Date", time.clone()),
        ("X-Amz-Expires", seconds.to_string()),
        ("X-Amz-SignedHeaders", names),
    ]);
    if let Some(token) = &keys.token {
        query.push(("X-Amz-Security-Token", token.0.clone()));
    }
    let query = request::query(&query);
    let asked = Asked {
        query: &query,
        ..*asked
    };
    let (_, signature) = signature(keys, &time, scope, &asked, headers, ANY_BODY);
    Secret(format!("{query}&X-Amz-Signature={signature}"))
}

fn time(now: Timestamp) -> String {
    now.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// Where and when a signature is good.
fn place(time: &str, (region, service): (&str, &str)) -> String {
    format!("{}/{region}/{service}/aws4_request", &time[..8])
}

/// These headers and the host, sorted as they are signed.
fn with_host<'a>(
    headers: &'a [(&'static str, String)],
    host: &'a str,
) -> Vec<(&'static str, &'a str)> {
    let headers = headers.iter();
    let mut all: Vec<_> = headers
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    all.push(("host", host));
    all.sort_unstable();
    all
}

fn names(headers: &[(&'static str, &str)]) -> String {
    let names: Vec<_> = headers.iter().map(|(name, _)| *name).collect();
    names.join(";")
}

/// The names of the signed headers, and the signature over all of it.
fn signature(
    keys: &Keys,
    time: &str,
    scope: (&str, &str),
    asked: &Asked<'_>,
    headers: &[(&'static str, String)],
    body: &str,
) -> (String, String) {
    let all = with_host(headers, asked.host);
    let names = names(&all);
    let path = if scope.1 == "s3" {
        asked.path.to_owned()
    } else {
        let parts: Vec<_> = asked.path.split('/').map(encoded).collect();
        parts.join("/")
    };
    let mut request = format!("{}\n{path}\n{}\n", asked.method, asked.query);
    for (name, value) in all {
        let _ = writeln!(request, "{name}:{}", value.trim());
    }
    let _ = write!(request, "\n{names}\n{body}");
    let (region, service) = scope;
    let place = place(time, scope);
    let text = format!(
        "AWS4-HMAC-SHA256\n{time}\n{place}\n{}",
        hash(request.as_bytes())
    );
    let first = format!("AWS4{}", keys.secret.0).into_bytes();
    let key = [&time[..8], region, service, "aws4_request"]
        .iter()
        .fold(first, |key, part| mac(&key, part));
    (names, hex(&mac(&key, &text)))
}

fn mac(key: &[u8], text: &str) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&key, text.as_bytes()).as_ref().to_vec()
}

fn hash(bytes: &[u8]) -> String {
    hex(sum(bytes).as_ref())
}

pub(crate) fn sum(bytes: &[u8]) -> digest::Digest {
    digest::digest(&digest::SHA256, bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(token: Option<&str>) -> Keys {
        Keys {
            id: "AKIDEXAMPLE".to_owned(),
            secret: Secret("wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".to_owned()),
            token: token.map(|token| Secret(token.to_owned())),
        }
    }

    /// The example `post-vanilla` that AWS publishes with its signature.
    #[test]
    fn it_signs_as_aws_does() {
        let now = "2015-08-30T12:36:00Z".parse().expect("a time");
        let scope = ("us-east-1", "service");
        let asked = Asked {
            method: "POST",
            host: "example.amazonaws.com",
            path: "/",
            query: "",
        };
        let headers = signed_as(&keys(None), now, scope, &asked, vec![], b"");
        assert_eq!(headers[0].1, "20150830T123600Z");
        assert_eq!(
            headers[1].1,
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
             SignedHeaders=host;x-amz-date, \
             Signature=5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b"
        );
    }

    #[test]
    fn no_secret_is_ever_shown() {
        let shown = format!("{:?}", keys(Some("a-token")));
        assert!(shown.contains("AKIDEXAMPLE"));
        assert!(
            !shown.contains("a-token") && !shown.contains("wJal"),
            "{shown}"
        );
    }

    /// AWS's own examples for S3: a part of an object, the lifecycle of a bucket, and a list with a query.
    #[test]
    fn it_signs_requests_to_a_bucket_as_aws_does() {
        let keys = Keys {
            id: "AKIAIOSFODNN7EXAMPLE".to_owned(),
            secret: Secret("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_owned()),
            token: None,
        };
        let now = "2013-05-24T00:00:00Z".parse().expect("a time");
        let range = vec![("range", "bytes=0-9".to_owned())];
        for (path, query, headers, signature) in [
            (
                "/test.txt",
                "",
                range,
                "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
            ),
            (
                "/",
                "lifecycle=",
                vec![],
                "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543",
            ),
            (
                "/",
                "max-keys=2&prefix=J",
                vec![],
                "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7",
            ),
        ] {
            let asked = Asked {
                method: "GET",
                host: "examplebucket.s3.amazonaws.com",
                path,
                query,
            };
            let scope = ("us-east-1", "s3");
            let headers = signed_as(&keys, now, scope, &asked, headers, b"");
            let last = &headers.last().expect("the signature").1;
            assert!(last.ends_with(signature), "{path}?{query}: {last}");
        }
        // The example of an address, for a day.
        let asked = Asked {
            method: "GET",
            host: "examplebucket.s3.amazonaws.com",
            path: "/test.txt",
            query: "",
        };
        let link = presigned(&keys, now, ("us-east-1", "s3"), &asked, &[], &[], 86400);
        let signature = "aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404";
        assert!(link.0.ends_with(signature), "{}", link.0);
        assert!(!format!("{link:?}").contains(signature));
    }
}
