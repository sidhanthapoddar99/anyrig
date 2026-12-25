//! What a deployment is called. Its number is unique only for one owner, so the ID holds both.

use std::fmt;

use anyrig_provider_contract::{Failure, FailureKind};
use serde::{Deserialize, Serialize};

/// The number of a deployment. It is a text and never a number, because it goes into an address as it came.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct Dseq(String);

impl TryFrom<String> for Dseq {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
        let is_zero = text.bytes().all(|byte| byte == b'0');
        if is_number && !is_zero && text.len() <= 20 {
            Ok(Self(text))
        } else {
            Err(format!("{text:?} is no number of a deployment"))
        }
    }
}

impl From<Dseq> for String {
    fn from(dseq: Dseq) -> Self {
        dseq.0
    }
}

impl fmt::Display for Dseq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `<owner>/<dseq>`, as anyrig keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Id {
    pub(crate) owner: String,
    pub(crate) dseq: Dseq,
}

impl Id {
    pub(crate) fn read(text: &str) -> Result<Self, Failure> {
        let parts = text.split_once('/').and_then(|(owner, dseq)| {
            let dseq = Dseq::try_from(dseq.to_owned()).ok()?;
            is_address(owner).then(|| Self {
                owner: owner.to_owned(),
                dseq,
            })
        });
        parts.ok_or_else(|| {
            Failure::new(
                FailureKind::Unsupported,
                format!("{text:?} is no ID of a deployment on Akash"),
            )
        })
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.dseq)
    }
}

/// An address on the network, such as `akash1…`.
pub(crate) fn is_address(text: &str) -> bool {
    text.strip_prefix("akash1").is_some_and(|rest| {
        (8..=90).contains(&rest.len())
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_owner_and_a_number_are_an_id() {
        let id = "akash1abcdefgh/30111000";
        assert_eq!(Id::read(id).expect("an ID").to_string(), id);
        for wrong in [
            "",
            "30111000",
            "akash1abcdefgh/",
            "akash1abcdefgh/0",
            "akash1abcdefgh/1?async=true",
            "akash1abcdefgh/1/2",
            "akash1ABCDEFGH/1",
            "../1",
        ] {
            assert!(Id::read(wrong).is_err(), "{wrong:?}");
        }
    }
}
