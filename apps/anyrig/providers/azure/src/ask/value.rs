//! Reading what Azure answers, and writing what goes into an address.

use jiff::Timestamp;
use serde_json::Value;

use crate::refused::{Refused, unreadable};

/// The path of an address that Azure gave, only when it leads to this very host over TLS. The token would go
/// with it.
pub(crate) fn path_at(address: &str, host: &str, what: &str) -> Result<String, Refused> {
    let refuse = || unreadable(what, "its next page is at another place");
    let rest = address.strip_prefix("https://").ok_or_else(refuse)?;
    let at = rest.find('/').ok_or_else(refuse)?;
    let (its_host, path) = rest.split_at(at);
    let its_host = its_host.strip_suffix(":443").unwrap_or(its_host);
    let is_plain = path
        .bytes()
        .all(|byte| byte.is_ascii_graphic() || byte == b' ');
    if !its_host.eq_ignore_ascii_case(host) || !is_plain {
        return Err(refuse());
    }
    Ok(path.replace(' ', "%20"))
}

/// A value inside a query or a path, with everything encoded that is not a plain letter.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The text at a path such as `properties/vmId`.
pub(crate) fn text<'v>(value: &'v Value, path: &str) -> Option<&'v str> {
    at(value, path)?.as_str()
}

pub(crate) fn at<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    path.split('/')
        .try_fold(value, |value, name| value.get(name))
}

/// The same, where an answer without it cannot be used.
pub(crate) fn needed<'v>(value: &'v Value, path: &str, what: &str) -> Result<&'v str, Refused> {
    let found = text(value, path).filter(|text| !text.is_empty());
    found.ok_or_else(|| unreadable(what, &format!("it has no {path}")))
}

pub(crate) fn time(value: &Value, path: &str) -> Option<Timestamp> {
    text(value, path)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::HOST;

    #[test]
    fn a_token_follows_no_page_to_another_host() {
        let here = |address: &str| path_at(address, HOST, "a list");
        assert_eq!(
            here("https://management.azure.com:443/a?b=c d")
                .ok()
                .as_deref(),
            Some("/a?b=c%20d")
        );
        for wrong in [
            "http://management.azure.com/a",
            "https://management.azure.com.example.com/a",
            "https://management.azure.com@example.com/a",
            "https://example.com/management.azure.com/",
            "https://management.azure.com",
            "/a",
        ] {
            assert!(here(wrong).is_err(), "{wrong}");
        }
    }
}
