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
    /// The idle ones first, the most expensive on top, and then the others. The person's own servers are among
    /// them, and none of those counts in any cost here.
    pub servers: Vec<ServerUse>,
    /// What the idle rented servers of the list that are paid in dollars cost together, per hour.
    pub idle_per_hour: Usd,
    /// The same in words, with the units where an account pays in those. Nothing without such a server.
    pub idle_price: Option<String>,
    /// What to say when there is no number yet, and how to get one.
    pub hint: Option<String>,
}

/// How busy one server is.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct ServerUse {
    pub server: RecordId,
    pub name: String,
    pub project: Option<String>,
    /// One of the person's own servers. Nobody bills it and nothing ends it, so it costs nothing while it is idle.
    pub is_own: bool,
    /// Nothing for an own server.
    pub server_type: Option<String>,
    /// On an own server the price that the person set. Nothing when they set none.
    pub price_per_hour: Option<Usd>,
    /// The price in words. Dollars that come from units never stand anywhere without them.
    pub price: String,
    pub open: bool,
    pub stands: Stands,
    /// When somebody last saw something of it, by a look or by the samples of a run.
    #[schemars(with = "Option<String>")]
    pub looked_at: Option<Timestamp>,
    /// Since when it gives no answer. Nothing when it answered the last time.
    #[schemars(with = "Option<String>")]
    pub silent_since: Option<Timestamp>,
    pub silent_why: Option<String>,
    /// Of all cores together, between the last two looks or in the last second of a run that is sampled.
    pub cpu_percent: Option<f64>,
    pub cores: Option<u32>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    /// The disk that holds `/`. Only a look reads it.
    pub disk_used_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    /// 0 when it has none, and nothing when nobody can tell.
    pub gpus: Option<u32>,
    /// Of all GPUs together, when somebody last saw it. Nothing without one.
    pub gpu_percent: Option<f64>,
    pub gpu_memory_used_bytes: Option<u64>,
    pub gpu_memory_total_bytes: Option<u64>,
    pub received_bytes_per_second: Option<u64>,
    pub sent_bytes_per_second: Option<u64>,
    /// The same in words, so that every face says it alike.
    pub words: Words,
    /// What it cost since it is idle, in dollars. Nothing for one that is not, for an own server, and for one that is
    /// paid in units.
    pub idle_cost: Option<Usd>,
    /// The same in words, with the units that it used.
    pub idle_cost_words: Option<String>,
    /// All that it was idle, and what that cost, as far as anybody saw. Only when one server is asked for.
    pub idle_in_all: Option<Idling>,
    /// The last 24 hours, first to last. An hour that nobody saw is not in it.
    pub hours: Vec<HourView>,
    /// Each value that nobody could tell, in a sentence.
    pub not_known: Vec<String>,
    /// Whether a look from outside is possible. Without ssh none is, and only the samples of a run say something.
    /// `stands` says why not.
    pub may_be_looked_at: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Is {
    Busy,
    Idle,
    /// It waits in a pool for somebody who needs it.
    Waiting,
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
    /// How to end it. Only for an idle rented one.
    pub fix: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Words {
    pub cpu: String,
    pub memory: String,
    pub disk: String,
    pub gpu: String,
    pub network: String,
    /// How long ago somebody last saw something of it.
    pub looked: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Idling {
    pub seconds: u64,
    /// Nothing when it cannot be told, for an own server, and for one that is paid in units.
    pub cost: Option<Usd>,
    /// The same in words, with the units that it used.
    pub cost_words: Option<String>,
}

/// What a server did in one hour. The means are over the time that was seen.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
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
    /// The means in words, so that every face rounds them alike.
    pub words: HourWords,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct HourWords {
    pub cpu: String,
    pub memory: String,
    pub gpu: String,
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
