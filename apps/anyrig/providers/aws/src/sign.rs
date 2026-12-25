//! The signature under a request, version 4. Every signed request here is a `POST` to `/`, so there is no query
//! to sign.

use std::fmt::{self, Write};

use jiff::Timestamp;
use ring::{digest, hmac};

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

/// The headers that show who sends this body, beside the one with the host.
pub(crate) fn signed(
    keys: &Keys,
    now: Timestamp,
    (region, service): (&str, &str),
    host: &str,
    mut headers: Vec<(&'static str, String)>,
    body: &str,
) -> Vec<(&'static str, String)> {
    let time = now.strftime("%Y%m%dT%H%M%SZ").to_string();
    let day = &time[..8];
    headers.push(("x-amz-date", time.clone()));
    if let Some(token) = &keys.token {
        headers.push(("x-amz-security-token", token.0.clone()));
    }
    let mut all: Vec<_> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    all.push(("host", host));
    all.sort_unstable();
    let names: Vec<_> = all.iter().map(|(name, _)| *name).collect();
    let names = names.join(";");
    let mut request = "POST\n/\n\n".to_owned();
    for (name, value) in all {
        let _ = writeln!(request, "{name}:{}", value.trim());
    }
    let _ = write!(request, "\n{names}\n{}", hash(body));
    let scope = format!("{day}/{region}/{service}/aws4_request");
    let text = format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{}", hash(&request));
    let first = format!("AWS4{}", keys.secret.0).into_bytes();
    let key = [day, region, service, "aws4_request"]
        .iter()
        .fold(first, |key, part| mac(&key, part));
    let signature = hex(&mac(&key, &text));
    headers.push((
        "authorization",
        format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={signature}",
            keys.id
        ),
    ));
    headers
}

fn mac(key: &[u8], text: &str) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&key, text.as_bytes()).as_ref().to_vec()
}

fn hash(text: &str) -> String {
    hex(digest::digest(&digest::SHA256, text.as_bytes()).as_ref())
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
        let headers = signed(&keys(None), now, scope, "example.amazonaws.com", vec![], "");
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
}
