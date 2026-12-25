//! A rented server, as every provider and every record describes it.

use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::money::Usd;

/// How long a server may take for a step, such as shutting down after its end. Every step gives up sooner,
/// so a server that takes longer has nobody at work on it.
pub const LATE: SignedDuration = SignedDuration::from_mins(10);

/// Where a server stands. A crash can stop anyrig between any two of these, so each one says what the
/// next command has to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ServerState {
    /// The record is written and the provider may have been asked. Look for the server by its tag.
    Wanted,
    /// The provider has it, and its end is not proved. Unless a start is still at work, end it.
    Pending,
    /// It proved that it ends by itself. It is in use.
    Proved,
    /// It is being ended. End it again until the provider says it is gone.
    Ending,
    /// The provider says it is gone, or it never existed. Nothing bills any more.
    Gone,
}

/// The account a server lives in. The profile's name alone is not enough: the same profile can point at
/// another account later, and an empty list from there would look like "the server is gone".
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Account {
    pub provider: String,
    pub profile: String,
    /// The provider's own ID of the account.
    pub account_id: String,
}

/// How the capacity is bought.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Capacity {
    OnDemand,
    /// Cheaper, and the provider may take it back at any time.
    Spot,
}

/// The key that a program gave with its request. Asking again with it gives the same server back, so a
/// program that crashed and tries again never pays for two.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RequestKey {
    /// It belongs to the record's requester. The same text from another one is another key.
    pub key: String,
    /// How long the server was wanted for. The rest of what was asked stands in the record, but its end
    /// moves with every extension.
    #[schemars(with = "String")]
    pub time: SignedDuration,
}

/// The server part of a record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Server {
    pub state: ServerState,
    /// The provider's own ID. Empty until the provider answers a start.
    pub provider_id: Option<String>,
    /// The IDs of what the provider made with it and what can stay or bill on its own: its disks, and at
    /// some providers its address. Only these are ever deleted with it.
    pub parts: Vec<String>,
    pub region: String,
    pub server_type: String,
    pub capacity: Capacity,
    pub price_per_hour: Usd,
    /// The latest end that money is reserved for.
    #[schemars(with = "String")]
    pub reserved_end: Timestamp,
    /// The end the server itself, or its provider, was read back to hold. Never copied from
    /// `reserved_end`: between the two lies the case where a server does not end.
    #[schemars(with = "Option<String>")]
    pub proved_end: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub gone_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<RequestKey>,
    #[serde(default, skip_serializing_if = "Taking::is_empty")]
    pub taking: Taking,
}

/// What belongs to a server that its provider may take back. Nothing of it is ever said of another one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Taking {
    /// What an hour cost at the start, where that is less than the most in `price_per_hour`. The cost so far
    /// goes by this one, and what is set aside goes by the most, because the price can rise meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_per_hour: Option<Usd>,
    /// Whether something on it watches for the provider's notice. Nothing when that was never tried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gives_notice: Option<bool>,
    /// When the provider said that it takes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub notice: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_how: Option<EndedHow>,
}

impl Taking {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Why a server is gone. It never proves that it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EndedHow {
    ByItself,
    ByYou,
    TakenBack,
    /// Its provider does not say it.
    NotKnown,
}

impl Server {
    /// What an hour of it counts as in the cost so far.
    pub fn hour_so_far(&self) -> Usd {
        self.taking.now_per_hour.unwrap_or(self.price_per_hour)
    }
}
