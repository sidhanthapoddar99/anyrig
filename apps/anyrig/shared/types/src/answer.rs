//! The envelope around every JSON answer.

use schemars::JsonSchema;
use serde::Serialize;

use crate::cause::Refusal;

/// The version of the JSON answers this anyrig writes. It goes up when a field changes its meaning or
/// goes away. A new field does not raise it, so a client must ignore fields it does not know.
pub const SCHEMA: u32 = 2;
/// The oldest version of the answers this anyrig still speaks. In version 1 every server had an end and every own
/// server an address. Whoever reads only that would take a server without an end for a broken answer.
pub const SCHEMA_MIN: u32 = 2;

/// Every `--json` answer is one of these: `result` when `ok`, `error` when not.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Envelope<T> {
    pub schema: u32,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Refusal>,
}

impl<T> Envelope<T> {
    pub fn new(answer: Result<T, Refusal>) -> Self {
        let (ok, result, error) = match answer {
            Ok(result) => (true, Some(result), None),
            Err(refusal) => (false, None, Some(refusal)),
        };
        Self {
            schema: SCHEMA,
            ok,
            result,
            error,
        }
    }
}

/// What `anyrig --version --json` and `GET /api/version` say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Version {
    pub name: String,
    pub version: String,
    pub schema_min: u32,
    pub schema_max: u32,
}

impl Version {
    pub fn of(version: &str) -> Self {
        Self {
            name: "anyrig".to_owned(),
            version: version.to_owned(),
            schema_min: SCHEMA_MIN,
            schema_max: SCHEMA,
        }
    }
}
