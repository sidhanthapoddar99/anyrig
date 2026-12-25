//! What a person wants for a job beside its command: its saves, and what may follow a server that is gone.

use std::collections::BTreeMap;

use anyrig_actions::{
    ANY,
    choose::{Kind, Pays, Wish},
    start::How,
};
use anyrig_catalog::need::Need;
use anyrig_types::{cause::Refusal, id::RecordId, money::Usd, server::Account};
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
    /// When to try again after the provider had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub next_try: Option<Timestamp>,
    /// The next server, once it is asked for. While one is open for it, exactly the same is asked again, so that
    /// never two start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<NextServer>,
    /// How many starts in a row gave no server on which the job went on.
    #[serde(default)]
    pub failed: u32,
    /// Where those were tried, so that the next one is tried elsewhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_there: Vec<Kind>,
}

/// Where a person said that the servers of a job may run. Each one is chosen inside of it when it is needed, by the
/// prices, the caps and the quotas of that moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Frame {
    /// Such as `cpus=8,mem=32G`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_type: Option<String>,
    /// A region, or `any`. Nothing for each account's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<String>,
    /// The logins that may pay. Every other one needs a new yes, also when it stands in the config by now.
    pub pays: Vec<Pays>,
    /// Whether the person named the account. Only then it may be one of strangers' machines without a word in the
    /// project file.
    #[serde(default)]
    pub is_named: bool,
}

impl Frame {
    pub(crate) fn need(&self) -> Result<Option<Need>, Refusal> {
        let need = self.need.as_ref().map(|text| text.parse());
        let need = need.transpose();
        need.map_err(|why| Refusal::internal(format!("The need of the job cannot be read: {why}")))
    }

    pub fn of(wish: &Wish, pays: Vec<Pays>) -> Self {
        Self {
            need: wish.need.as_ref().map(Need::written),
            server_type: wish.server_type.clone(),
            region: wish.region.clone(),
            near: wish.near.clone(),
            pays,
            is_named: wish.account.as_ref().is_some_and(|name| name != ANY),
        }
    }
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
