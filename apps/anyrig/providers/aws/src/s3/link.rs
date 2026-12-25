//! An address that reads or writes one object for a while. A server gets it in place of a login.

use anyrig_provider_contract::{Failure, FailureKind, Link, Way};
use jiff::{SignedDuration, Timestamp};

use super::{Name, object::path};
use crate::{
    call::Caller,
    sign::{Asked, presigned},
};

/// AWS takes no longer one.
const LONGEST: SignedDuration = SignedDuration::from_hours(7 * 24);
/// Pieces have these numbers.
const PIECES: std::ops::RangeInclusive<u32> = 1..=10_000;

/// A key for something new. Programs shorten an address that climbs, and then its signature is for another file.
fn checked(key: &str) -> Result<&str, Failure> {
    if key.split('/').any(|part| part == "." || part == "..") {
        let why = format!("{key:?} cannot be the name of a file in a bucket");
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    Ok(key)
}

impl Caller {
    /// It ends no later than the keys that sign it, whatever was asked for, and says so in its end. A file is written
    /// only where there is none, because two copies must never mix. A piece belongs to one copy anyway.
    pub(super) async fn link(
        &self,
        name: Name<'_>,
        key: &str,
        way: Way,
        piece: Option<(&str, u32)>,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let path = path(checked(key)?)?;
        let (keys, end) = self.login.keys_until(&self.client, &*self.clock).await?;
        let now = self.clock.now();
        let until = end.map_or(until, |end| end.min(until)).min(now + LONGEST);
        let seconds = until.duration_since(now).as_secs();
        if seconds < 1 {
            let why = "The address would have ended before anybody could use it";
            return Err(Failure::new(FailureKind::Unsupported, why));
        }
        let mut query = Vec::new();
        if let Some((copy, number)) = piece {
            if !PIECES.contains(&number) {
                let why = format!("AWS takes pieces 1 to 10000, and this is piece {number}");
                return Err(Failure::new(FailureKind::Unsupported, why));
            }
            query.push(("partNumber", number.to_string()));
            query.push(("uploadId", copy.to_owned()));
        }
        let (method, headers) = match way {
            Way::Get => ("GET", Vec::new()),
            Way::Put if piece.is_some() => ("PUT", Vec::new()),
            Way::Put => ("PUT", vec![("if-none-match", "*".to_owned())]),
        };
        let host = name.host();
        let asked = Asked {
            method,
            host: &host,
            path: &path,
            query: "",
        };
        let scope = (name.region, "s3");
        let query = presigned(&keys, now, scope, &asked, &query, &headers, seconds);
        let headers = headers.into_iter();
        Ok(Link {
            url: format!("https://{host}{path}?{}", query.0),
            headers: headers
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            until: now + SignedDuration::from_secs(seconds),
        })
    }
}
