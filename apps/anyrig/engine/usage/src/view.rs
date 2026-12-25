//! What every face shows of the use of servers and runs. The command line, the terminal UI and the web app draw
//! from these and work out no mean of their own. What nobody saw is null, and `not_known` says why.

use anyrig_types::{id::RecordId, money::Usd, used::RunUse};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advice::Advice;

/// How busy the open servers are.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ServersUse {
    #[schemars(with = "String")]
    pub read_at: Timestamp,
    /// Whether anyrig looks at the servers by itself, and after how many quiet minutes one is called idle.
    pub watch: bool,
    pub idle_minutes: u32,
    /// The idle ones first, the most expensive on top, and then the others.
    pub servers: Vec<ServerUse>,
    /// What every idle server of the list costs together, per hour.
    pub idle_per_hour: Usd,
    /// What to say when there is no number yet, and how to get one.
    pub hint: Option<String>,
}

/// How busy one server is.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ServerUse {
    pub server: RecordId,
    pub name: String,
    pub project: Option<String>,
    pub server_type: String,
    pub price_per_hour: Usd,
    pub open: bool,
    pub stands: Stands,
    /// When somebody last saw something of it.
    #[schemars(with = "Option<String>")]
    pub looked_at: Option<Timestamp>,
    /// Since when it gives no answer. Nothing when it answered the last time.
    #[schemars(with = "Option<String>")]
    pub silent_since: Option<Timestamp>,
    pub silent_why: Option<String>,
    /// Of all cores together, between the last two looks.
    pub cpu_percent: Option<f64>,
    pub cores: Option<u32>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    /// The disk that holds `/`.
    pub disk_used_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    /// 0 when it has none.
    pub gpus: Option<u32>,
    /// Of all GPUs together, at the last look. Nothing without one.
    pub gpu_percent: Option<f64>,
    pub gpu_memory_used_bytes: Option<u64>,
    pub gpu_memory_total_bytes: Option<u64>,
    pub received_bytes_per_second: Option<u64>,
    pub sent_bytes_per_second: Option<u64>,
    /// The same in words, so that every face says it alike.
    pub words: Words,
    /// What it cost since it is idle. Nothing for one that is not.
    pub idle_cost: Option<Usd>,
    /// All that it was idle, and what that cost, as far as anybody saw. Only when one server is asked for.
    pub idle_in_all: Option<Idling>,
    /// The last 24 hours, first to last. An hour that nobody saw is not in it.
    pub hours: Vec<HourView>,
    /// Each value that nobody could tell, in a sentence.
    pub not_known: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Is {
    Busy,
    Idle,
    NotKnown,
}

/// Whether it does something. Nothing is ever ended by it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Stands {
    pub is: Is,
    /// The sign and the word, such as `○ idle for 2h 05m`.
    pub word: String,
    #[schemars(with = "Option<String>")]
    pub idle_since: Option<Timestamp>,
    /// Why nobody can tell.
    pub why: Option<String>,
    /// How to end it. Only for an idle one.
    pub fix: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Words {
    pub cpu: String,
    pub memory: String,
    pub disk: String,
    pub gpu: String,
    pub network: String,
    /// How old the last look is.
    pub looked: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Idling {
    pub seconds: u64,
    pub cost: Option<Usd>,
}

/// What a server did in one hour. The means are over the time that was seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub struct HourView {
    #[schemars(with = "String")]
    pub hour: Timestamp,
    pub seconds_seen: u32,
    pub idle_seconds: u32,
    pub cpu_percent: Option<f64>,
    pub cpu_highest_percent: Option<f64>,
    pub memory_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub gpu_highest_percent: Option<f64>,
    pub network_bytes_per_second: Option<u64>,
}

/// What a run used, and which machine would have done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RunReport {
    pub run: RecordId,
    pub server: RecordId,
    pub server_name: Option<String>,
    pub command: Vec<String>,
    /// Nothing while it still runs, and nothing when nobody saw how it ended.
    pub used: Option<RunUse>,
    pub advice: Option<Advice>,
    /// The same in words, in the order in which a face shows them.
    pub facts: Vec<Fact>,
    /// Why the prices of today are not here, when somebody asked for them.
    pub no_prices: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
}

pub(crate) fn percent(thousandths: u64) -> f64 {
    let tenths = u32::try_from(thousandths).unwrap_or(u32::MAX);
    f64::from(tenths) / 10.0
}
