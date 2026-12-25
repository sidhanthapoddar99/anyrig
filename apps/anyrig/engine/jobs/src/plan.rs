//! What a person wants for a job beside its command: its saves, and what may follow a server that is gone.

use std::collections::BTreeMap;

use anyrig_actions::{
    choose::Kind,
    frame::{Frame, Tries},
    start::How,
};
use anyrig_types::{id::RecordId, money::Usd, server::Account};
use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A bucket that anyrig made, by its record. The record says at which provider it lies and with which login it is
/// used, so it need not be the account of the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InBucket {
    pub id: RecordId,
    /// Its name here, for a person.
    pub name: String,
}

/// Where the saves of a job go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SaveTo {
    /// Into the home of this computer, and only while it is on.
    Here,
    /// Into this bucket. It goes on without this computer.
    Bucket(InBucket),
}

/// What of a job is saved, and how often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavePlan {
    /// Each inside the job's folder.
    pub paths: Vec<String>,
    #[schemars(with = "String")]
    pub every: SignedDuration,
    pub to: SaveTo,
    /// The most that one save may hold.
    pub most_bytes: u64,
}

impl SavePlan {
    pub const fn bucket(&self) -> Option<&InBucket> {
        match &self.to {
            SaveTo::Bucket(bucket) => Some(bucket),
            SaveTo::Here => None,
        }
    }
}

/// What to ask for when the job needs another server. A person said yes to that once, with the most that all of
/// them may cost and the longest time. Without both there is no such thing in a job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Again {
    pub name: String,
    pub description: String,
    pub project: Option<String>,
    /// The project file that was in force. It is read again before each server, because it may allow less now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_file: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub account: Account,
    pub server_type: String,
    pub region: String,
    pub paid: How,
    /// The image or snapshot that each of its servers starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<RecordId>,
    /// How much each of its servers sends to the internet, as somebody said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_out_gib: Option<u64>,
    /// What was left to anyrig. Without it every server starts at the place above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    #[schemars(with = "String")]
    pub time: SignedDuration,
    /// The most that all servers of the job may cost together.
    pub max_usd: Usd,
    /// Every server of the job has ended by then.
    #[schemars(with = "String")]
    pub until: Timestamp,
    /// The next server, once it is asked for. While one is open for it, exactly the same is asked again, so that
    /// never two start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<NextServer>,
    /// How the last starts of a next one went.
    #[serde(flatten)]
    pub tries: Tries,
}

/// One more server for a job, as it was asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NextServer {
    #[schemars(with = "String")]
    pub time: SignedDuration,
    pub max_usd: Usd,
    /// The kind of machine, and who pays for it.
    #[serde(flatten)]
    pub what: Kind,
    /// Why it runs there, when anyrig chose the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
