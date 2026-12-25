//! An address that opens one file until a time, so that a server needs no login.
//!
//! It is signed with a key that Azure gives this login for a while. The key ends by itself, and it can do no
//! more than the login behind it.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind, Link, Way};
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::{SignedDuration, Timestamp};
use ring::hmac;
use sha2::{Digest, Sha256};

use super::Place;
use crate::{
    call::{Caller, Sent},
    refused::{Refused, unreadable},
    value::encode,
};

/// The version of the storage requests. The text that is signed differs from version to version, so the two are
/// one choice.
pub(super) const VERSION: &str = "2022-11-02";
/// Azure gives such a key for seven days at most.
const LONGEST: SignedDuration = SignedDuration::from_hours(7 * 24);
/// The clocks of two computers are never the same.
const BEFORE: SignedDuration = SignedDuration::from_mins(5);

/// The keys that are held in memory, by storage account.
#[derive(Default)]
pub(crate) struct Signing(tokio::sync::Mutex<BTreeMap<String, Key>>);

/// It has no `Debug`, because everybody who has it can sign.
#[derive(Clone)]
struct Key {
    /// The IDs of the login and of its tenant.
    person: String,
    tenant: String,
    start: String,
    expiry: String,
    service: String,
    version: String,
    value: Vec<u8>,
    until: Timestamp,
}

pub(super) fn moment(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A short name for a longer text, out of letters and digits.
pub(super) fn short_name(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The path of a file, encoded for an address. The `/` in its name stay.
pub(super) fn path(place: &Place, key: &str) -> Result<String, Failure> {
    let is_good = !key.is_empty()
        && key.len() <= 1024
        && !key.chars().any(char::is_control)
        && !key.split('/').any(|part| part == "." || part == "..");
    if !is_good {
        let why = format!("{key:?} cannot be the name of a file at Azure");
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    let parts: Vec<_> = key.split('/').map(encode).collect();
    Ok(format!("/{}/{}", place.container, parts.join("/")))
}

/// The query that opens this one file.
fn query(
    place: &Place,
    name: &str,
    rights: &str,
    until: Timestamp,
    now: Timestamp,
    key: &Key,
) -> String {
    let (start, end) = (moment(now - BEFORE), moment(until));
    let resource = format!("/blob/{}/{}/{name}", place.account, place.container);
    // Every field has its line, also the ones that are not used.
    let lines = [
        rights,
        &start,
        &end,
        &resource,
        &key.person,
        &key.tenant,
        &key.start,
        &key.expiry,
        &key.service,
        &key.version,
        // Other people that it is for, and a mark for the logs.
        "",
        "",
        "",
        // From any address, because that of a server is not known here.
        "",
        "https",
        VERSION,
        // One file, not a snapshot and with no encryption of its own.
        "b",
        "",
        "",
        // Headers that the answer would have to carry.
        "",
        "",
        "",
        "",
        "",
    ];
    let signer = hmac::Key::new(hmac::HMAC_SHA256, &key.value);
    let signature = hmac::sign(&signer, lines.join("\n").as_bytes());
    let fields = [
        ("sp", rights),
        ("st", &start),
        ("se", &end),
        ("skoid", &key.person),
        ("sktid", &key.tenant),
        ("skt", &key.start),
        ("ske", &key.expiry),
        ("sks", &key.service),
        ("skv", &key.version),
        ("spr", "https"),
        ("sv", VERSION),
        ("sr", "b"),
        ("sig", &STANDARD.encode(signature.as_ref())),
    ];
    let fields = fields.map(|(name, value)| format!("{name}={}", encode(value)));
    fields.join("&")
}

impl Caller {
    /// `more` is added to the query and is not signed. Azure signs only what the address opens.
    pub(super) async fn signed(
        &self,
        place: &Place,
        name: &str,
        way: Way,
        until: Timestamp,
        more: &str,
    ) -> Result<Link, Failure> {
        let now = self.clock.now();
        let ahead = until.duration_since(now);
        if ahead <= SignedDuration::ZERO || ahead > LONGEST - BEFORE {
            let why = "An address of a file at Azure can open it for a week at most";
            return Err(
                Failure::new(FailureKind::Unsupported, why).with_fix("Ask for a shorter time")
            );
        }
        let path = path(place, name)?;
        let key = self.signing_key(place, until, now).await?;
        // `c` makes a new file and `w` writes over an old one.
        let rights = match way {
            Way::Get => "r",
            Way::Put => "cw",
        };
        let query = query(place, name, rights, until, now, &key);
        let headers = match way {
            Way::Put if more.is_empty() => {
                vec![("x-ms-blob-type".to_owned(), "BlockBlob".to_owned())]
            }
            _ => Vec::new(),
        };
        Ok(Link {
            url: format!("https://{}{path}?{query}{more}", place.host()),
            headers,
            until,
        })
    }

    async fn signing_key(
        &self,
        place: &Place,
        until: Timestamp,
        now: Timestamp,
    ) -> Result<Key, Refused> {
        let mut held = self.signing.0.lock().await;
        if let Some(key) = held.get(&place.account).filter(|key| key.until >= until) {
            return Ok(key.clone());
        }
        // An hour more than is asked for, so that the next files need no new one.
        let end = (until + SignedDuration::from_hours(1)).min(now + LONGEST - BEFORE);
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><KeyInfo><Start>{}</Start><Expiry>{}</Expiry></KeyInfo>",
            moment(now - BEFORE),
            moment(end)
        );
        let what = "give a key to sign with";
        let host = place.host();
        let mut sent = Sent::storage(
            "POST",
            &host,
            "/?restype=service&comp=userdelegationkey".to_owned(),
            now,
            what,
        );
        sent.headers
            .push(("content-type", "application/xml".to_owned()));
        sent.body = body.into_bytes();
        let answer = self.send(sent).await?;
        let key = read_key(&answer.text(), end).map_err(|why| unreadable(what, &why))?;
        held.insert(place.account.clone(), key.clone());
        Ok(key)
    }
}

fn read_key(text: &str, until: Timestamp) -> Result<Key, String> {
    let document = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'));
    let document = document.map_err(|why| why.to_string())?;
    let field = |name: &str| {
        let mut all = document.root_element().children();
        let found = all
            .find(|child| child.has_tag_name(name))
            .and_then(|child| child.text());
        found
            .map(str::to_owned)
            .ok_or_else(|| format!("it has no {name}"))
    };
    let value = STANDARD.decode(field("Value")?);
    Ok(Key {
        person: field("SignedOid")?,
        tenant: field("SignedTid")?,
        start: field("SignedStart")?,
        expiry: field("SignedExpiry")?,
        service: field("SignedService")?,
        version: field("SignedVersion")?,
        value: value.map_err(|_| "its key is no key".to_owned())?,
        until,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_opens_one_file_and_holds_no_key() {
        let place = Place::read("mine123/runs").expect("a bucket");
        let now: Timestamp = "2026-01-01T00:00:00Z".parse().expect("a time");
        let until = now + SignedDuration::from_hours(1);
        let key = Key {
            person: "person".to_owned(),
            tenant: "tenant".to_owned(),
            start: moment(now),
            expiry: moment(until),
            service: "b".to_owned(),
            version: VERSION.to_owned(),
            value: b"secret".to_vec(),
            until,
        };
        let of = |name: &str| query(&place, name, "r", until, now, &key);
        assert_ne!(of("a"), of("b"), "the signature is for one name");
        assert!(of("a").contains("&sr=b&"));
        assert!(!of("a").contains(&STANDARD.encode(b"secret")));
        assert_eq!(path(&place, "a b/c").expect("a path"), "/runs/a%20b/c");
        for wrong in ["", "../x", "a/./b", "a\nb"] {
            assert!(path(&place, wrong).is_err(), "{wrong:?}");
        }
    }
}
