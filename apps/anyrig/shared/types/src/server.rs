//! A rented server, as every provider and every record describes it.

use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    id::RecordId,
    money::Usd,
    units::{self, OwnPrice},
    words,
};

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

/// The servers that one request started together, and the place of this one among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Group {
    /// The ID of its first server, so that two groups with one name are never taken for one.
    pub id: RecordId,
    pub name: String,
    /// From 1.
    pub number: u32,
    /// How many were asked for. There may be fewer.
    pub asked: u32,
}

impl Group {
    /// The label that every server of a group carries, with the group's name. Whoever gives a label of that name
    /// keeps their own value.
    pub const LABEL: &str = "group";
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
    /// The same hour in the unit that the account really pays with. Nothing where that is dollars, or where the
    /// provider did not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_price: Option<Box<OwnPrice>>,
    /// What bills on in an hour after its own end, such as a disk, until anyrig deletes it. Nothing when nothing
    /// does or when nobody knows it. Then the whole time counts at the full price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_end_per_hour: Option<Usd>,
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
    /// It was found gone, and nobody here ended it or saw it go. After its planned end it may have run on, and before
    /// it something else ended it. So `gone_at` is the latest moment that it can have been.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_end_unknown: bool,
    /// No ssh reaches it. anyrig works on it over its provider's own connection, and a program on it ends it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_linked: bool,
    /// Since when its provider does not show that it runs, although it can end itself only while it does. Its disk
    /// may bill on. Nothing for every other server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub not_running_since: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<RequestKey>,
    /// Nothing for a server that was asked for alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    /// The job that ends this server once its work is done. The lock with this name is held while the job is
    /// at work, so a free one says that its program died and that nobody ends the server any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<RecordId>,
    /// The record of the image or snapshot that it started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<RecordId>,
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
    /// Whether something on it watches for the provider's notice. Nothing when that was never tried. It is false from
    /// the first moment on where the provider gives none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gives_notice: Option<bool>,
    /// Whether it only stands still once it is taken back, so that its disk bills on until anyrig ends it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stands_still: bool,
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

    /// What a person knows of the warning before a spot server is taken back.
    pub const fn warning(&self) -> &'static str {
        match self.gives_notice {
            Some(true) => "its provider announces it shortly before it takes this one back",
            Some(false) => "none, its provider may take this one back without a word",
            None => "not known, because nothing on it watches for one yet",
        }
    }
}

/// How a server came to its end. It never proves that the server is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EndedHow {
    /// Its own end came.
    ByItself,
    /// anyrig ended it, for a person or a program.
    ByYou,
    /// Its provider took it back.
    TakenBack,
    /// It was gone before its planned end, and nobody here had ended it.
    WentEarly,
    /// Its provider does not say it.
    NotKnown,
}

impl EndedHow {
    /// For a list or a page, behind a word such as "Ended".
    pub const fn words(self) -> &'static str {
        match self {
            Self::ByItself => "by itself",
            Self::ByYou => "by you",
            Self::TakenBack => "taken back by its provider",
            Self::WentEarly => "before its end, by nobody here",
            Self::NotKnown => "not known",
        }
    }
}

impl Server {
    /// What an hour of it costs, in words. A price that can rise is said with the most that it can rise to, because
    /// that is what counts against the caps.
    pub fn price(&self) -> String {
        let most = units::price(self.price_per_hour, self.own_price.as_deref());
        self.taking.now_per_hour.map_or_else(
            || most.clone(),
            |now| format!("{} now, and never more than {most}", words::price(now)),
        )
    }

    /// What an hour of it counts as in the cost so far.
    pub fn hour_so_far(&self) -> Usd {
        self.taking.now_per_hour.unwrap_or(self.price_per_hour)
    }
}
