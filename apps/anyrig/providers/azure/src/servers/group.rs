//! The group of one server: its name, the names in it and the ID that anyrig keeps.
//!
//! Each server has a group of its own with the record's ID in its name. All names inside are fixed, so what
//! anyrig made there can be told from what somebody else put there.

use std::collections::BTreeMap;

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use serde_json::{Map, Value, json};

pub(crate) use super::own::{
    COMPUTE_API, DEPLOY_API, DISKS_API, GROUPS_API, NETWORK_API, NO_GROUP, NO_THING, Own,
    SCHEDULE_API,
};
use crate::{
    call::Caller,
    refused::Refused,
    value::{needed, text},
};

const PREFIX: &str = "anyrig-";
/// The end of an ID whose group had no machine when it was found.
const NONE: &str = "none";

/// The tag with the record's ID.
pub(crate) const TAG: &str = "anyrig-tag";
/// The tag that says how far a start came.
pub(crate) const STATE: &str = "anyrig-state";
pub(crate) const NAME: &str = "anyrig-name";
pub(crate) const PROJECT: &str = "anyrig-project";
pub(crate) const END: &str = "anyrig-end";
pub(crate) const PENDING: &str = "pending";
pub(crate) const PROVED: &str = "proved";

/// The ID of a server, as anyrig keeps it: `anyrig-<record>/<vmId>`. The path of a machine can be made again,
/// and its `vmId` cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Id {
    pub(crate) tag: RecordId,
    /// `None` for a group in which there was no machine.
    pub(crate) vm: Option<String>,
}

impl Id {
    pub(crate) fn read(text: &str) -> Result<Self, Failure> {
        let read = || {
            let (group, vm) = text.split_once('/')?;
            let tag = group.strip_prefix(PREFIX)?.parse().ok()?;
            let vm = (vm != NONE).then(|| vm.to_owned());
            let is_good = vm.as_deref().is_none_or(is_uuid);
            is_good.then_some(Self { tag, vm })
        };
        read().ok_or_else(|| {
            let why = format!("{text:?} is no ID of a server at Azure");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    pub(crate) fn text(tag: &RecordId, vm: Option<&str>) -> String {
        format!("{PREFIX}{tag}/{}", vm.unwrap_or(NONE))
    }
}

pub(crate) fn name(tag: &RecordId) -> String {
    format!("{PREFIX}{tag}")
}

/// The record whose group this is, by its name alone. It is no proof of anything.
pub(crate) fn tag_in(name: &str) -> Option<RecordId> {
    name.strip_prefix(PREFIX)?.parse().ok()
}

pub(crate) fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

pub(crate) fn uuid(bytes: [u8; 16]) -> String {
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The name of a region goes into addresses and into filters.
pub(crate) fn region(name: &str) -> Result<&str, Refused> {
    let is_one = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    if !name.is_empty() && name.len() <= 40 && name.bytes().all(is_one) {
        return Ok(name);
    }
    let why = format!("{name:?} is no region of Azure. One looks like eastus");
    Err(Refused::none(FailureKind::WrongRegion, why))
}

/// A group as Azure describes it.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    pub(crate) region: String,
    /// Such as `Succeeded` or `Deleting`.
    pub(crate) state: String,
    pub(crate) tags: BTreeMap<String, String>,
}

impl Group {
    pub(crate) fn is_of(&self, tag: &RecordId) -> bool {
        self.tags.get(TAG).map(String::as_str) == Some(tag.as_str())
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.tags.get(STATE).map(String::as_str) != Some(PROVED)
    }

    pub(crate) fn is_leaving(&self) -> bool {
        self.state.eq_ignore_ascii_case("Deleting")
    }
}

pub(crate) fn tags_of(value: &Value) -> BTreeMap<String, String> {
    let all = value.get("tags").and_then(Value::as_object);
    let one = |(name, value): (&String, &Value)| Some((name.clone(), value.as_str()?.to_owned()));
    all.into_iter().flatten().filter_map(one).collect()
}

/// The tags of everything that a start makes. A tag at Azure has at most 256 letters.
pub(crate) fn tags(
    tag: &RecordId,
    name: &str,
    project: Option<&str>,
    end: Option<Timestamp>,
) -> Value {
    let mut tags = Map::new();
    let mut add = |key: &str, value: &str| {
        let value: String = value.chars().take(256).collect();
        tags.insert(key.to_owned(), json!(value));
    };
    add(TAG, tag.as_str());
    add(STATE, PENDING);
    add(NAME, name);
    if let Some(project) = project {
        add(PROJECT, project);
    }
    if let Some(end) = end {
        add(END, &end.strftime("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    Value::Object(tags)
}

impl Caller {
    pub(crate) fn group_path(&self, tag: &RecordId) -> String {
        format!("{}/resourcegroups/{}", self.subscription(), name(tag))
    }

    pub(crate) fn own_path(&self, tag: &RecordId, own: Own) -> String {
        format!(
            "{}/providers/{}/{}",
            self.group_path(tag),
            own.kind(),
            own.name()
        )
    }

    /// `None` only when Azure says that there is no such group.
    pub(crate) async fn group(&self, tag: &RecordId) -> Result<Option<Group>, Refused> {
        let what = "show the server's group";
        let path = format!("{}?{GROUPS_API}", self.group_path(tag));
        let said = match self.get(&path, what).await {
            Ok(said) => said.body,
            Err(no) if no.is_missing(NO_GROUP) => return Ok(None),
            Err(other) => return Err(other),
        };
        Ok(Some(Group {
            region: needed(&said, "location", what)?.to_owned(),
            state: text(&said, "properties/provisioningState")
                .unwrap_or("not known")
                .to_owned(),
            tags: tags_of(&said),
        }))
    }

    /// One thing of the group. `None` only when Azure says that it is not there.
    pub(crate) async fn own(&self, tag: &RecordId, own: Own) -> Result<Option<Value>, Refused> {
        let path = format!("{}?{}", self.own_path(tag, own), own.api());
        match self.get(&path, "show a part of the server").await {
            Ok(said) => Ok(Some(said.body)),
            Err(no) if no.is_missing(NO_THING) => Ok(None),
            Err(other) => Err(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG_TEXT: &str = "rec_00000000000000000000000000";
    const VM: &str = "0a1b2c3d-0000-0000-0000-00000000000f";

    #[test]
    fn an_id_is_read_back_and_nothing_else_is_one() {
        let tag: RecordId = TAG_TEXT.parse().expect("an ID");
        for vm in [None, Some(VM)] {
            let id = Id::read(&Id::text(&tag, vm)).expect("an ID");
            assert_eq!((&id.tag, id.vm.as_deref()), (&tag, vm));
        }
        for wrong in [
            "",
            "anyrig-rec_1/none",
            "i-0123",
            &format!("anyrig-{TAG_TEXT}"),
            &format!("anyrig-{TAG_TEXT}/"),
            &format!("anyrig-{TAG_TEXT}/../x"),
            &format!("{TAG_TEXT}/{VM}"),
        ] {
            assert!(Id::read(wrong).is_err(), "{wrong}");
        }
        assert!(is_uuid(&uuid([7; 16])));
    }

    #[test]
    fn a_region_is_a_plain_word() {
        assert!(region("eastus2").is_ok());
        for wrong in ["", "East US", "eastus' or 1 eq 1", "a/b"] {
            assert!(region(wrong).is_err(), "{wrong}");
        }
    }
}
