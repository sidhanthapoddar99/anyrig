//! What stays at a provider without a server, as every face shows it.

use std::collections::BTreeMap;

use anyrig_types::{
    id::RecordId,
    kept::{Built, KeptState, UseFor, What},
    money::Usd,
    words::{cost, count},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::Snapshot;

/// A bucket, a snapshot or an image. It bills until it is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct KeptView {
    pub id: RecordId,
    pub what: What,
    pub name: String,
    pub project: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub provider: String,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<String>,
    pub profile: String,
    pub account_id: String,
    pub region: String,
    pub state: KeptState,
    /// True until the provider says that it is gone.
    pub open: bool,
    pub provider_id: Option<String>,
    /// The server that it came from.
    pub of: Option<RecordId>,
    /// Only for a bucket.
    pub use_for: Option<UseFor>,
    #[schemars(with = "String")]
    pub created_at: Timestamp,
    #[schemars(with = "String")]
    pub delete_on: Timestamp,
    /// Whether that date has passed, and whether it comes within three days.
    pub is_past: bool,
    pub is_soon: bool,
    /// Whether anyrig deletes it at that date. A bucket for files stays until a person deletes it.
    pub goes_at_its_date: bool,
    /// The size that was read last. Nothing while nobody has read it.
    pub bytes: Option<u64>,
    /// The size that its cost is counted from now.
    pub counts_as: u64,
    #[schemars(with = "Option<String>")]
    pub read_at: Option<Timestamp>,
    /// Whether the provider may bill for less, such as for a snapshot that shares its blocks.
    pub size_is_most: bool,
    pub per_gib_month: Usd,
    /// Zero once it is gone.
    pub per_month: Usd,
    /// anyrig's own count, never too low.
    pub cost_so_far: Usd,
    /// The processor that a server from it needs, and the least disk.
    pub arch: Option<String>,
    pub disk_gib: Option<u32>,
    /// What an image was built from.
    pub built: Option<Built>,
    #[schemars(with = "Option<String>")]
    pub gone_at: Option<Timestamp>,
}

impl Snapshot {
    /// What is kept without a server and what that costs, such as "2 buckets and 1 image, $3.10 a month". Nothing
    /// only when nothing is kept. Something that nobody can read here is named too, because it costs money.
    pub fn kept_text(&self) -> Option<String> {
        let open = |what| {
            let all = self.kept.iter();
            all.filter(|one| one.open && one.what == what).count()
        };
        let kinds = What::ALL.map(|what| (open(what), what.word()));
        let parts: Vec<_> = kinds
            .into_iter()
            .filter(|(many, _)| *many > 0)
            .map(|(many, word)| count(many, word))
            .collect();
        let text = match parts.as_slice() {
            [] if self.spending.kept_at_least => {
                return Some(
                    "something that cannot be read here, at a cost that is not known".to_owned(),
                );
            }
            [] => return None,
            [one] => one.clone(),
            [first @ .., last] => format!("{} and {last}", first.join(", ")),
        };
        let least = if self.spending.kept_at_least {
            "at least "
        } else {
            ""
        };
        Some(format!(
            "{text}, {least}{} a month",
            cost(self.spending.kept_per_month)
        ))
    }
}
