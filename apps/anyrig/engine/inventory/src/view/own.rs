use anyrig_types::{id::RecordId, money::Usd, specs::Specs};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::standing::OwnState;

/// One of the person's own servers. anyrig never starts or ends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct OwnServerView {
    /// The ID of its record. Nothing before somebody confirmed its host key.
    pub id: Option<RecordId>,
    pub name: String,
    pub state: OwnState,
    /// The command that a person types next, such as the one that confirms its host key. Nothing when all is
    /// well. No screen does it for them, because a host key has to be compared.
    pub next: Option<String>,
    /// Where it answers, as config.toml says. Nothing when it stands there no more.
    pub ssh: Option<String>,
    pub description: String,
    /// What an hour costs the person. Nothing when they set none, and then it is free.
    pub price_per_hour: Option<Usd>,
    /// The confirmed host key, as people compare it.
    pub host_key_fingerprint: Option<String>,
    /// When it was last asked how it is.
    #[schemars(with = "Option<String>")]
    pub asked_at: Option<Timestamp>,
    /// When it last answered that. All facts below are from then, and each is nothing when it is not known.
    #[schemars(with = "Option<String>")]
    pub checked_at: Option<Timestamp>,
    pub system: Option<String>,
    pub specs: Option<Specs>,
    /// The same as a person reads it.
    pub has: Option<String>,
    pub free_memory_mib: Option<u64>,
    pub free_disk_mib: Option<u64>,
    /// How many processes wanted to run at once over the last minute, in hundredths.
    pub load_percent: Option<u64>,
    /// Tools that a copy or a run needs and that are not there.
    pub tools_missing: Option<Vec<String>>,
    /// How far its clock is ahead of this computer's.
    pub clock_off_seconds: Option<i64>,
    /// The folder there under which anyrig works.
    pub folder: Option<String>,
    /// The own server through which it is reached.
    pub via: Option<String>,
    /// The program through which it is reached.
    pub tunnel: Option<String>,
    /// Commands of anyrig that are open on it.
    pub open_runs: usize,
    /// How long at least one command of anyrig ran on it, over all time. Nothing when it is not known.
    pub seconds_used: Option<u64>,
    /// What that time cost by the person's own price. It is in no total and in no cap.
    pub cost: Option<Usd>,
}
