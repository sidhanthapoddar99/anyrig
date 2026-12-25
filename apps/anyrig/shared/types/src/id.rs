//! IDs. Each kind has its own type, so a record's ID can never be passed where a node's is meant.

use std::{fmt, str::FromStr};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// 128 bits in base 32.
const ID_LEN: usize = 26;
/// 160 bits in base 32: enough of a public key's hash that nobody can make a second key with it.
const NODE_LEN: usize = 32;

/// A text that is not an ID of the kind it was read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidId {
    pub text: String,
    pub expected: &'static str,
}

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not {}", self.text, self.expected)
    }
}

impl std::error::Error for InvalidId {}

fn valid(text: &str, prefix: &str, len: usize) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == len && rest.bytes().all(|b| ALPHABET.contains(&b)))
}

/// Base 32, high bits first, padded with zero bits at the front, so the texts sort as the bytes do.
fn base32(bytes: &[u8], len: usize) -> String {
    let mut out = vec![b'0'; len];
    let (mut buffer, mut bits, mut at) = (0_u32, 0_u32, len);
    for byte in bytes.iter().rev() {
        buffer |= u32::from(*byte) << bits;
        bits += 8;
        while bits >= 5 && at > 0 {
            at -= 1;
            out[at] = ALPHABET[(buffer & 31) as usize];
            buffer >>= 5;
            bits -= 5;
        }
    }
    if bits > 0 && at > 0 {
        out[at - 1] = ALPHABET[(buffer & 31) as usize];
    }
    out.into_iter().map(char::from).collect()
}

macro_rules! text_id {
    ($(#[$doc:meta])* $name:ident, $prefix:literal, $len:expr, $expected:literal) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(try_from = "String", into = "String")]
        #[schemars(with = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = InvalidId;

            fn from_str(text: &str) -> Result<Self, InvalidId> {
                if valid(text, $prefix, $len) {
                    Ok(Self(text.to_owned()))
                } else {
                    Err(InvalidId { text: text.to_owned(), expected: $expected })
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidId;

            fn try_from(text: String) -> Result<Self, InvalidId> {
                text.parse()
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }
    };
}

text_id!(
    /// One record. It starts with the time it was made, so records sort in the order they were written.
    RecordId,
    "rec_",
    ID_LEN,
    "a record ID"
);
text_id!(
    /// One computer that runs anyrig. It comes from the node's public key, so nobody else can claim it.
    NodeId,
    "node_",
    NODE_LEN,
    "a node ID"
);

impl RecordId {
    /// `millis` is the time since 1970, of which 48 bits are kept, and `random` is fresh random bytes.
    pub fn from_parts(millis: u64, random: [u8; 10]) -> Self {
        let mut bytes = [0_u8; 16];
        bytes[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
        bytes[6..].copy_from_slice(&random);
        Self(format!("rec_{}", base32(&bytes, ID_LEN)))
    }

    /// When it was made, as the time since 1970 that it starts with.
    pub fn millis(&self) -> u64 {
        // The first ten letters hold two zero bits and the 48 bits of the time.
        let letters = self.0.bytes().skip("rec_".len()).take(10);
        letters.fold(0, |sum, letter| {
            let value = ALPHABET.iter().position(|one| *one == letter);
            (sum << 5) | value.unwrap_or_default() as u64
        })
    }
}

impl NodeId {
    /// `hash` is the SHA-256 of the node's public key. The first 160 bits are kept.
    pub fn from_key_hash(hash: &[u8; 32]) -> Self {
        Self(format!("node_{}", base32(&hash[..20], NODE_LEN)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_sort_by_time() {
        let first = RecordId::from_parts(1_000, [255; 10]);
        let second = RecordId::from_parts(1_001, [0; 10]);
        assert!(first < second);
        assert_eq!(first.as_str().parse(), Ok(first.clone()));
    }

    #[test]
    fn a_record_says_when_it_was_made() {
        for millis in [0, 1, 1_767_225_600_123, (1 << 48) - 1] {
            assert_eq!(RecordId::from_parts(millis, [255; 10]).millis(), millis);
        }
    }

    #[test]
    fn base32_keeps_every_bit() {
        assert_eq!(base32(&[0xff; 20], NODE_LEN), "z".repeat(NODE_LEN));
        assert_eq!(base32(&[0; 16], ID_LEN), "0".repeat(ID_LEN));
        assert_eq!(base32(&[0xff; 16], ID_LEN), format!("7{}", "z".repeat(25)));
        let mut one = [0_u8; 16];
        one[15] = 1;
        assert_eq!(base32(&one, ID_LEN), format!("{}1", "0".repeat(25)));
    }

    #[test]
    fn refuses_another_kind_and_an_empty_text() {
        let record = RecordId::from_parts(1, [1; 10]);
        assert!(record.as_str().parse::<NodeId>().is_err());
        assert!("".parse::<RecordId>().is_err());
        assert!("rec_".parse::<RecordId>().is_err());
        assert!(serde_json::from_str::<NodeId>("\"\"").is_err());
    }
}
