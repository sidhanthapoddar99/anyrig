//! What Google says of a session, and the names that belong to a record of anyrig.
//!
//! Google calls a session a runtime. It has no tag, no time of its start and no end, so its ID has to say whose
//! it is, and anyrig chooses that ID before it asks for the session.

use anyrig_types::id::RecordId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::google::refused::{Refused, unreadable};

const NAME: &str = "runtimes/";
/// Google's word in place of a card, for a machine without one.
const NO_CARD: &str = "NONE";

/// The machine of a session, in Google's own words. They go back to Google as they came.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Spec {
    pub(crate) variant: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) accelerator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shape: Option<String>,
}

impl Spec {
    /// `None` when it does not say what it is.
    pub(crate) fn read(said: &Value) -> Option<Self> {
        let text = |name: &str| said.get(name).and_then(Value::as_str).map(str::to_owned);
        // Google writes a word such as `ACCELERATOR_UNSPECIFIED` for what it does not say.
        let known = |name: &str| text(name).filter(|word| !word.ends_with("UNSPECIFIED"));
        Some(Self {
            variant: known("variant")?,
            accelerator: known("accelerator"),
            shape: known("shape"),
        })
    }

    /// The graphics card or the TPU, where there is one.
    pub(crate) fn card(&self) -> Option<&str> {
        self.accelerator.as_deref().filter(|word| *word != NO_CARD)
    }

    /// Whether `came` is certainly another machine than this one. What Google leaves out says nothing.
    pub(crate) fn is_another(&self, came: &Self) -> bool {
        let is_another_shape =
            matches!((&self.shape, &came.shape), (Some(own), Some(came)) if own != came);
        self.variant != came.variant
            || came.accelerator.is_some() && self.card() != came.card()
            || is_another_shape
    }
}

/// Where the session answers. It has no `Debug`, because the token opens the session to everybody.
#[derive(Clone)]
pub(crate) struct Connection {
    pub(crate) url: String,
    pub(crate) token: String,
    pub(crate) until: Option<Timestamp>,
}

pub(crate) struct Runtime {
    pub(crate) id: String,
    pub(crate) spec: Option<Spec>,
    pub(crate) connection: Option<Connection>,
}

impl Runtime {
    pub(crate) fn read(call: &str, said: &Value) -> Result<Self, Refused> {
        let name = said.get("name").and_then(Value::as_str);
        let id = name.and_then(|name| name.strip_prefix(NAME));
        let id = id.filter(|id| !id.is_empty() && !id.contains('/'));
        let id = id.ok_or_else(|| unreadable(call, "it has a session without a name"))?;
        let connection = said.get("connectionInfo").and_then(|info| {
            let text = |name: &str| info.get(name)?.as_str().map(str::to_owned);
            Some(Connection {
                url: text("url")?,
                token: text("token")?,
                until: text("expireTime").and_then(|time| time.parse().ok()),
            })
        });
        Ok(Self {
            id: id.to_owned(),
            spec: said.get("runtimeSpec").and_then(Spec::read),
            connection,
        })
    }

    /// The record that this session's ID names. Everybody on the account can choose such an ID, so it proves
    /// nothing by itself.
    pub(crate) fn tag(&self) -> Option<RecordId> {
        record(&self.id)
    }
}

/// The ID of the session for a record. Google takes small letters, digits and dashes, 63 at most.
pub(crate) fn id_of(record: &RecordId) -> String {
    record.as_str().replace('_', "-")
}

/// When the record was made, which is before Google was asked for its session.
pub(crate) fn made_at(record: &RecordId) -> Timestamp {
    let millis = i64::try_from(record.millis()).unwrap_or(i64::MAX);
    Timestamp::from_millisecond(millis).unwrap_or(Timestamp::MAX)
}

/// The record that an ID of a session belongs to. `None` when anyrig did not choose it.
pub(crate) fn record(id: &str) -> Option<RecordId> {
    let rest = id.strip_prefix("rec-")?;
    format!("rec_{rest}").parse().ok()
}

/// The ID of the request that starts the session of a record. It is the same for the same record, so Google
/// sees a second one as the first one again. It has the form of a random UUID, which Google asks for.
pub(crate) fn request_id(record: &RecordId) -> String {
    let hash = Sha256::digest(format!("colab-start:{record}"));
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |from: usize, to: usize| &hex[from..to];
    format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_and_its_session_name_each_other() {
        let first = RecordId::from_parts(1_766_600_000_000, [7; 10]);
        let id = id_of(&first);
        assert!(id.len() <= 63 && !id.contains('_'), "{id}");
        assert_eq!(record(&id), Some(first.clone()));
        assert_eq!(record("m-s-1abc"), None);
        assert_eq!(record("rec-1"), None);
        let asked = request_id(&first);
        assert_eq!(asked, request_id(&first));
        assert_eq!((asked.len(), &asked[14..15]), (36, "4"));
        assert!("89ab".contains(&asked[19..20]), "{asked}");
        assert_ne!(
            asked,
            request_id(&RecordId::from_parts(1_766_600_000_000, [8; 10]))
        );
    }

    #[test]
    fn a_machine_without_a_card_is_the_same_in_both_of_googles_forms() {
        let spec = |variant: &str, card: Option<&str>, shape: Option<&str>| Spec {
            variant: variant.to_owned(),
            accelerator: card.map(str::to_owned),
            shape: shape.map(str::to_owned),
        };
        let cpu = spec("VARIANT_CPU", Some("NONE"), Some("SHAPE_STANDARD"));
        assert_eq!(cpu.card(), None);
        assert!(!cpu.is_another(&spec("VARIANT_CPU", None, Some("SHAPE_STANDARD"))));
        assert!(cpu.is_another(&spec("VARIANT_CPU", Some("NONE"), Some("SHAPE_HIGHMEM"))));
        assert!(cpu.is_another(&spec("VARIANT_GPU", Some("A100"), None)));
        let t4 = spec("VARIANT_GPU", Some("T4"), None);
        assert!(t4.is_another(&spec("VARIANT_GPU", Some("L4"), None)));
        assert!(!t4.is_another(&spec("VARIANT_GPU", None, None)));
    }

    #[test]
    fn a_session_without_a_name_is_no_session() {
        for said in [
            serde_json::json!({}),
            serde_json::json!({"name": "runtimes/"}),
            serde_json::json!({"name": "operations/op-1"}),
            serde_json::json!({"name": "runtimes/a/b"}),
        ] {
            assert!(Runtime::read("runtimes.get", &said).is_err(), "{said}");
        }
    }
}
