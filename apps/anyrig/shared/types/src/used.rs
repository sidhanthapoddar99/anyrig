//! What a run used of its server, summed up once at its end and kept for ever, because the seconds behind it
//! are not.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    id::RecordId,
    money::Usd,
    server::{Account, Capacity},
    specs::Specs,
    units::OwnPrice,
};

/// What one run used. A field that nobody saw is nothing here, and never a zero.
///
/// A row that is kept must stay readable for ever, so a later version only adds fields that may be missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunUse {
    pub run: RecordId,
    pub server: RecordId,
    pub project: Option<String>,
    pub command: Vec<String>,
    #[schemars(with = "String")]
    pub started_at: Timestamp,
    #[schemars(with = "String")]
    pub ended_at: Timestamp,
    pub seconds: u64,
    /// How many of them were seen.
    pub seconds_seen: u64,
    /// Whether somebody looked at every second, which are the samples of a run. Without that the highest values are only the highest of the
    /// moments that were seen, and a peak between two of them is not known.
    pub every_second: bool,
    /// False when another run was open on that server at the same time. The numbers then belong to all of them.
    pub alone: bool,
    /// Thousandths of a core.
    pub cores_mean: Option<u64>,
    /// 95 percent of the time it used no more than this.
    pub cores_p95: Option<u64>,
    pub cores_peak: Option<u64>,
    /// For how many seconds more than 95 percent of all cores were busy.
    #[serde(default)]
    pub cpu_full_seconds: Option<u64>,
    pub memory_peak_mib: Option<u64>,
    /// How many GPUs the server had, and 0 for none.
    pub gpus: Option<u32>,
    /// Thousandths of what all GPUs together can do.
    pub gpu_mean: Option<u32>,
    pub gpu_p95: Option<u32>,
    /// Of all GPUs together.
    pub gpu_memory_peak_mib: Option<u64>,
    /// Bytes.
    pub net_in: Option<u64>,
    pub net_out: Option<u64>,
    pub disk_written: Option<u64>,
    /// What the server had, as it was seen on it. A model that nobody named is nothing.
    pub machine: Specs,
    pub account: Account,
    /// Nothing for one of the person's own servers, here and in the next two.
    pub region: Option<String>,
    pub server_type: Option<String>,
    pub capacity: Option<Capacity>,
    /// On an own server the price that the person set. Nothing when they set none.
    pub price_per_hour: Option<Usd>,
    /// The same hour in the unit that the account really pays with. Nothing where it pays in dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_price: Option<OwnPrice>,
    /// The price of the server for the time that it ran. Runs can overlap, so these are never added up.
    pub cost: Option<Usd>,
}
