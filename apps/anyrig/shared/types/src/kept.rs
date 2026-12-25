//! What stays at a provider without a server: a bucket, a snapshot of a disk, an image. Each one bills until
//! somebody deletes it, so each has a record, a date and a cost like a server.

use jiff::{SignedDuration, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{id::RecordId, money::Usd};

/// The size that a price counts in. Providers say GB and most of them count this one, and a smaller unit would
/// make a cost too small.
pub const GIB: u64 = 1 << 30;

/// A day, as a date of a kept thing counts it.
pub const DAY: SignedDuration = SignedDuration::from_hours(24);

/// How long before its date a person hears of it.
pub const SOON: SignedDuration = SignedDuration::from_hours(3 * 24);

/// One record kind holds all three, because their state, proof, date and money follow the same rules.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    Bucket,
    Snapshot,
    Image,
}

impl What {
    pub const ALL: [Self; 3] = [Self::Bucket, Self::Snapshot, Self::Image];

    /// The word for it, which is its command too.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Bucket => "bucket",
            Self::Snapshot => "snapshot",
            Self::Image => "image",
        }
    }
}

/// What a bucket is for. It decides what happens at its date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum UseFor {
    /// Data and results. What lies in it may exist nowhere else, so no date ever deletes it.
    Files,
    /// What jobs put away while they run. Its files and the bucket go at its date.
    Saves,
}

impl UseFor {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Saves => "saves",
        }
    }
}

/// The front of the name of each file that anyrig saves by itself in a bucket for saves. Only below it does a provider
/// delete by age, so a file that a person puts beside it never goes that way.
pub const SAVES: &str = "anyrig/saves/";

/// Where a kept thing stands. A crash can stop anyrig between any two of these, so each one says what the next
/// command has to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeptState {
    /// The record is written and the provider may have been asked. Look for it by its tag.
    Wanted,
    /// The provider has it and is not done with it, or nobody has checked yet that it is closed to others.
    Making,
    /// It can be used.
    Ready,
    /// It is being deleted. Delete it again until the provider says that it is gone.
    Ending,
    /// The provider says that it is gone, or it never existed. Nothing bills any more.
    Gone,
}

impl KeptState {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Wanted => "asked for",
            Self::Making => "being made",
            Self::Ready => "ready",
            Self::Ending => "being deleted",
            Self::Gone => "gone",
        }
    }
}

/// How large it was at one moment. Between two of them the larger one counts, because nobody knows when it
/// grew.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Size {
    #[schemars(with = "String")]
    pub at: Timestamp,
    pub bytes: u64,
}

/// What an image was built from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Built {
    /// The name under `[images]` in the person's config.
    pub list_name: String,
    /// The SHA-256 of everything in the recipe's folder, so that a changed recipe shows.
    pub recipe: String,
    /// Whether a server from it has answered ssh, proved its end and passed the check.
    pub is_tried: bool,
    /// Whether it counts only after such a server. False for one that was built without a try, because the person
    /// said so.
    #[serde(default)]
    pub needs_try: bool,
    /// How long the recipe ran, in seconds. A start from the image saves that much.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_seconds: Option<u64>,
}

/// The part of a record for what is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Kept {
    pub what: What,
    pub state: KeptState,
    /// The provider's own ID. Empty until the provider has answered.
    pub provider_id: Option<String>,
    /// What the provider made with it and what bills on its own, such as the snapshots below an image. Only
    /// these are ever deleted with it.
    pub parts: Vec<String>,
    pub region: String,
    /// The record of the server that it came from.
    pub of: Option<RecordId>,
    /// Only for a bucket.
    pub use_for: Option<UseFor>,
    /// Every kept thing has one, because a thing without a date is forgotten and bills for years.
    #[schemars(with = "String")]
    pub delete_on: Timestamp,
    /// What it counts as until somebody has read its size.
    pub most_bytes: u64,
    /// The size that was read last. One that cannot be read never replaces it.
    pub size: Option<Size>,
    /// What the copies that have not ended yet can still add. The database adds it up at each reading, so it is no
    /// part of what is written, and two copies at the same time both count.
    #[serde(skip)]
    pub coming: u64,
    /// Whether the provider bills for less than `size`, such as for a snapshot that shares its blocks.
    #[serde(default)]
    pub size_is_most: bool,
    pub per_gib_month: Usd,
    /// The processor of the server that it came from, because a disk starts on no other one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    /// The least disk that a server needs to start from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_gib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<Built>,
    /// When the provider made it. Nothing while that is not known.
    #[schemars(with = "Option<String>")]
    pub made_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub gone_at: Option<Timestamp>,
    /// The files of a bucket that is being deleted go with it only when nobody has changed them after this. That is
    /// the newest one that the person saw. Nothing means that nobody agreed to lose a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub files_go: Option<Timestamp>,
}

impl Kept {
    /// Whether anyrig deletes it once its date has passed. A bucket for files only asks for a look then.
    pub fn goes_at_its_date(&self) -> bool {
        self.use_for != Some(UseFor::Files)
    }

    /// The bytes that count now: those that were read last, or the most it can be until then, and what is coming.
    pub fn counts_as(&self) -> u64 {
        self.known_bytes().saturating_add(self.coming)
    }

    /// The bytes that were read last, or the most it can be until somebody has read them.
    pub fn known_bytes(&self) -> u64 {
        self.size.map_or(self.most_bytes, |size| size.bytes)
    }
}
