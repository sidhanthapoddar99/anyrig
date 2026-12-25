//! What a person sees of something that is kept, or that would be.

use anyrig_storage::Quote;
use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    kept::{KeptState, UseFor, What},
    money::Usd,
    record::Record,
    words::{bytes, clean, cost},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    CapLeft, Engine, Settled,
    engine::View,
    room::{Line, caps},
};

/// Something that a making or a new date gave, or would give.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Kept {
    /// True when it was only shown what would happen, and nothing was changed.
    pub planned: bool,
    /// Nothing for the plan of a new one.
    pub id: Option<RecordId>,
    pub what: What,
    pub name: String,
    pub project: Option<String>,
    pub provider: String,
    /// The account's name in the config, and nothing when it stands there no more.
    pub account: Option<String>,
    pub region: String,
    pub state: KeptState,
    /// The server that it came from.
    pub of: Option<RecordId>,
    /// Only for a bucket.
    pub use_for: Option<UseFor>,
    #[schemars(with = "String")]
    pub delete_on: Timestamp,
    /// Whether anyrig deletes it at that date. A bucket for files stays until a person deletes it.
    pub goes_at_its_date: bool,
    /// The size that its cost is counted from.
    pub counts_as_bytes: u64,
    pub per_gib_month: Usd,
    pub per_month: Usd,
    /// What it costs from now until its date.
    pub until_its_date: Usd,
    /// What is left of each cap that covers it. Empty when no cap was asked.
    pub caps: Vec<CapLeft>,
    /// What earlier programs had left halfway. A plan settles nothing.
    pub settled: Vec<Settled>,
    #[serde(skip)]
    view: View,
}

impl Kept {
    pub fn planned(quote: Quote, engine: &Engine) -> Result<Self, Refusal> {
        Ok(Self {
            planned: true,
            id: None,
            caps: quote.rooms.into_iter().map(CapLeft::from).collect(),
            ..Self::of(quote.record, engine)?
        })
    }

    pub fn done(record: Record, settled: Vec<Settled>, engine: &Engine) -> Result<Self, Refusal> {
        Ok(Self {
            settled,
            ..Self::of(record, engine)?
        })
    }

    fn of(record: Record, engine: &Engine) -> Result<Self, Refusal> {
        let kept = record.kept();
        let kept =
            kept.ok_or_else(|| Refusal::internal(format!("Record {} is nothing kept", record.id)))?;
        let left = kept.delete_on.duration_since(engine.now());
        let account = &record.account;
        let named = engine
            .config
            .account_of(&account.provider, &account.profile);
        Ok(Self {
            planned: false,
            what: kept.what,
            region: kept.region.clone(),
            state: kept.state,
            of: kept.of.clone(),
            use_for: kept.use_for,
            delete_on: kept.delete_on,
            goes_at_its_date: kept.goes_at_its_date(),
            counts_as_bytes: kept.counts_as(),
            per_gib_month: kept.per_gib_month,
            per_month: anyrig_caps::per_month(kept.per_gib_month, kept.counts_as())?,
            until_its_date: anyrig_caps::cost_of_keeping(
                kept.per_gib_month,
                kept.counts_as(),
                left,
            )?,
            caps: Vec::new(),
            settled: Vec::new(),
            account: named.map(|(name, _)| name.to_owned()),
            view: engine.view(),
            id: Some(record.id),
            name: record.name,
            project: record.project,
            provider: account.provider.clone(),
        })
    }

    /// Everything about it, for a person who has to agree to it.
    pub fn facts(&self) -> Vec<Line> {
        let account = self.account.as_deref().unwrap_or("not in config.toml");
        let mut lines = vec![
            (
                match self.what {
                    What::Bucket => "Bucket",
                    What::Snapshot => "Snapshot",
                    What::Image => "Image",
                },
                self.name.clone(),
            ),
            (
                "Where",
                format!("{}, {}, account {account}", self.provider, self.region),
            ),
        ];
        if let Some(use_for) = self.use_for {
            lines.push(("For", use_for.word().to_owned()));
        }
        lines.extend([
            (
                "Counts as",
                format!(
                    "{}, until its real size is known",
                    bytes(self.counts_as_bytes)
                ),
            ),
            (
                "Price",
                format!("{} for each GiB and month", self.per_gib_month),
            ),
            ("In a month", cost(self.per_month)),
            ("Until its date", cost(self.until_its_date)),
            ("Date", self.view.when(self.delete_on)),
            ("Then", self.then().to_owned()),
        ]);
        lines.extend(caps(&self.caps, CapLeft::text));
        lines
    }

    /// What happens at the date.
    const fn then(&self) -> &'static str {
        if matches!(self.use_for, Some(UseFor::Saves)) {
            "anyrig deletes its saves and the files that it copied there, and then the bucket. With a file of somebody \
             else in it the bucket stays. The provider can also delete each save by its age. That rule takes only what \
             lies in anyrig/saves/ there, and no other file"
        } else if self.goes_at_its_date {
            "anyrig deletes it, the next time that it starts or makes something"
        } else {
            "Nothing is deleted. anyrig asks you to look at it, and it goes on costing money"
        }
    }

    /// What came of it.
    pub fn says(&self) -> String {
        let (word, name) = (self.what.word(), clean(&self.name));
        let id = self.id.as_ref().map(RecordId::as_str).unwrap_or_default();
        let state = match self.state {
            KeptState::Ready => "is ready",
            KeptState::Making | KeptState::Wanted => {
                "is being made, and that goes on without anyrig"
            }
            KeptState::Ending => "is being deleted",
            KeptState::Gone => "is gone",
        };
        format!(
            "{word} {name} {state}. Its ID is {id}. Its date is {}.",
            self.view.when(self.delete_on)
        )
    }
}
