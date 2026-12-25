//! Deleting something that is kept, and deleting old files of a bucket.

use anyrig_storage::Folder;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    money::Usd,
    words::{bytes, clean, cost, count},
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use super::find::Found;
use crate::{Engine, room::Line};

/// Something that is about to go, as a person sees it before they agree.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Removal {
    /// True when it was only shown what would happen, and nothing was changed.
    pub planned: bool,
    pub id: RecordId,
    /// Nothing when the record cannot be read.
    pub what: Option<What>,
    pub name: Option<String>,
    /// How many files lie in a bucket, and how many bytes. Nothing for the other two.
    pub files: Option<u64>,
    pub bytes: Option<u64>,
    /// What it costs in a month until it is gone. Nothing when that is not known.
    pub per_month: Option<Usd>,
    /// It was gone before this.
    pub was_gone: bool,
}

impl Removal {
    /// Looks at it, and changes nothing. The files of a bucket are counted to the end, because a person agrees to
    /// lose exactly those.
    pub async fn of(engine: &Engine, found: &Found) -> Result<Self, Refusal> {
        let kept = found.record.as_ref().and_then(|record| record.kept());
        let per_month =
            kept.map(|kept| anyrig_caps::per_month(kept.per_gib_month, kept.counts_as()));
        let mut removal = Self {
            planned: true,
            id: found.id.clone(),
            what: found.what,
            name: found.name.clone(),
            files: None,
            bytes: kept.map(|kept| kept.counts_as()),
            per_month: per_month.transpose()?,
            was_gone: !found.open,
        };
        if found.open
            && found.what == Some(What::Bucket)
            && let Some(id) = kept.and_then(|kept| kept.provider_id.as_deref())
        {
            let provider = engine.provider(&found.provider, &found.profile)?;
            let folder = engine.keeping(&*provider).look_into(id, "", None).await?;
            removal.files = Some(folder.files);
            removal.bytes = Some(folder.bytes);
        }
        Ok(removal)
    }

    pub fn facts(&self) -> Vec<Line> {
        let mut lines = vec![(
            "Deletes",
            format!(
                "{} {}, {}",
                self.what.map_or("what cannot be read", What::word),
                self.name.as_deref().unwrap_or_default(),
                self.id
            ),
        )];
        if let Some(files) = self.files {
            lines.push(("Files", files_text(files)));
        }
        if let Some(size) = self.bytes {
            lines.push(("Size", bytes(size)));
        }
        if let Some(per_month) = self.per_month {
            lines.push(("Saves in a month", cost(per_month)));
        }
        lines
    }

    pub fn says(&self) -> String {
        let word = self.what.map_or("the kept thing", What::word);
        let name = clean(self.name.as_deref().unwrap_or(self.id.as_str()));
        if self.was_gone {
            format!("{word} {name} was gone already.")
        } else {
            format!("{word} {name} is gone. Its provider says so.")
        }
    }
}

/// What so many bytes cost in a month at this price.
pub fn per_month(per_gib_month: Usd, bytes: u64) -> Result<Usd, Refusal> {
    anyrig_caps::per_month(per_gib_month, bytes)
}

pub fn files_text(files: u64) -> String {
    count(usize::try_from(files).unwrap_or(usize::MAX), "file")
}

/// Deletes it, and returns when the provider says that it is gone. `files` is the number that the person saw.
pub async fn remove(engine: &Engine, found: &Found, files: Option<u64>) -> Result<(), Refusal> {
    let provider = engine.provider(&found.provider, &found.profile)?;
    engine.keeping(&*provider).delete(&found.id, files).await
}

/// Only the whole name deletes a bucket with files in it, because `y` is typed too easily.
pub fn typed(name: &str, typed: &str) -> Result<(), Refusal> {
    if typed.trim() == name.trim() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::Stopped,
        format!("That is not the name {name}, so nothing was deleted"),
        "Ask again, and type the whole name",
    ))
}

/// What lies in a bucket or in a folder of it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Contents {
    pub id: RecordId,
    pub name: String,
    pub prefix: String,
    pub files: u64,
    pub bytes: u64,
    /// True when it holds more than anyrig counts.
    pub at_least: bool,
    #[schemars(with = "Option<String>")]
    pub oldest: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub newest: Option<Timestamp>,
    /// What these files cost in a month.
    pub per_month: Usd,
    /// The first folders, the largest first. An empty name stands for the files that lie in none.
    pub folders: Vec<Part>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Part {
    pub name: String,
    pub files: u64,
    pub bytes: u64,
}

/// Looks into a bucket now.
pub async fn look(engine: &Engine, found: &Found, prefix: &str) -> Result<Contents, Refusal> {
    let provider = engine.provider(&found.provider, &found.profile)?;
    let (record, folder) = engine.keeping(&*provider).show(&found.id, prefix).await?;
    let price = record.kept().map(|kept| kept.per_gib_month);
    let price = price.ok_or_else(|| Refusal::internal("A bucket without its price"))?;
    let per_month = anyrig_caps::per_month(price, folder.bytes)?;
    Ok(Contents::of(
        record.id,
        record.name,
        prefix,
        folder,
        per_month,
    ))
}

impl Contents {
    fn of(id: RecordId, name: String, prefix: &str, folder: Folder, per_month: Usd) -> Self {
        let parts = folder.by_folder.into_iter();
        let mut folders: Vec<_> = parts
            .map(|(name, (files, bytes))| Part { name, files, bytes })
            .collect();
        folders.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Self {
            id,
            name,
            prefix: prefix.to_owned(),
            files: folder.files,
            bytes: folder.bytes,
            at_least: folder.at_least,
            oldest: folder.oldest,
            newest: folder.newest,
            per_month,
            folders,
        }
    }
}

/// Old files of a bucket that would go, or went.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Cleaned {
    /// True when it was only shown what would happen, and nothing was changed.
    pub planned: bool,
    pub id: RecordId,
    pub name: String,
    pub prefix: String,
    /// Only files that nobody has changed since then.
    #[schemars(with = "String")]
    pub before: Timestamp,
    pub files: u64,
    pub bytes: u64,
    /// What they cost in a month.
    pub per_month: Usd,
}
