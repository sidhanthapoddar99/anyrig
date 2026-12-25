//! Which kept thing a name or an ID means. A name only finds it. Whether it may be deleted is for its proof to say.

use anyrig_base::kept_proof::{FoundKept, KeptProof, unreadable};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{KeptState, What},
    record::Record,
};

use crate::Engine;

/// One kept thing that this computer knows of.
#[derive(Clone, Debug)]
pub struct Found {
    pub id: RecordId,
    /// Nothing when nobody can read it.
    pub what: Option<What>,
    pub provider: String,
    /// The login that it was made with, by its name in the provider's own config.
    pub profile: String,
    pub name: Option<String>,
    pub open: bool,
    /// Missing when it cannot be read or was lost.
    pub record: Option<Record>,
}

impl Found {
    fn of_record(record: Record) -> Self {
        Self {
            id: record.id.clone(),
            what: record.kept().map(|kept| kept.what),
            provider: record.account.provider.clone(),
            profile: record.account.profile.clone(),
            name: Some(record.name.clone()),
            open: record.is_open(),
            record: Some(record),
        }
    }

    /// Its record, which everything but deleting it needs.
    pub fn on_record(self) -> Result<Record, Refusal> {
        self.record.ok_or_else(|| {
            Refusal::new(
                Cause::RecordDamaged,
                format!(
                    "The record of {} cannot be read, so it can only be deleted",
                    self.id
                ),
                format!("Delete it by its ID: anyrig bucket rm {}", self.id),
            )
        })
    }

    /// Its name with its ID, for a sentence.
    pub fn called(&self) -> String {
        self.name.as_ref().map_or_else(
            || self.id.to_string(),
            |name| format!("{name} ({})", self.id),
        )
    }
}

/// The one thing of this kind that the name or ID means. For something whose record is lost or damaged the ID is
/// enough, whatever its kind is.
pub fn one(engine: &Engine, what: What, word: &str) -> Result<Found, Refusal> {
    match word.parse() {
        Ok(id) => by_id(engine, what, &id),
        Err(_) => by_name(engine, what, word),
    }
}

fn by_id(engine: &Engine, what: What, id: &RecordId) -> Result<Found, Refusal> {
    match engine.store.get(id)? {
        Some(Row::Sound(record)) => match record.kept().map(|kept| kept.what) {
            Some(its) if its == what => Ok(Found::of_record(*record)),
            Some(its) => Err(Refusal::new(
                Cause::NotFound,
                format!(
                    "{id} is no {} but the {} {}",
                    what.word(),
                    its.word(),
                    record.name
                ),
                format!("Use the command for it: anyrig {} ls", its.word()),
            )),
            None => Err(none(what, id.as_str(), &[])),
        },
        Some(Row::Damaged(damaged)) if damaged.is_kept() => Ok(Found {
            id: id.clone(),
            what: None,
            provider: damaged.account.provider,
            profile: damaged.account.profile,
            name: None,
            open: damaged.open,
            record: None,
        }),
        Some(Row::Damaged(_)) => Err(none(what, id.as_str(), &[])),
        None => match KeptProof::read(&engine.home, id)? {
            FoundKept::Whole(proof) => Ok(Found {
                id: id.clone(),
                what: Some(proof.what),
                provider: proof.provider,
                profile: proof.profile,
                name: Some(proof.name),
                open: true,
                record: None,
            }),
            FoundKept::Unreadable => Err(unreadable(&engine.home, id)),
            FoundKept::Missing => Err(none(what, id.as_str(), &[])),
        },
    }
}

/// An open one with this name, else the newest past one, so that deleting it again is no error. That one never
/// stands in for an open one whose name nobody can read.
fn by_name(engine: &Engine, what: What, name: &str) -> Result<Found, Refusal> {
    let records = engine.store.list(false)?;
    let damaged = records.damaged.iter();
    let unknown: Vec<_> = damaged
        .filter(|one| one.open && one.is_kept())
        .map(|one| one.id.clone())
        .collect();
    let mut called: Vec<_> = records
        .sound
        .into_iter()
        .filter(|record| record.owner == engine.node && record.name == name)
        .filter(|record| record.kept().is_some_and(|kept| kept.what == what))
        .collect();
    called.sort_by(|a, b| b.id.cmp(&a.id));
    let open: Vec<_> = called.iter().filter(|record| record.is_open()).collect();
    match open.as_slice() {
        [one] => return Ok(Found::of_record((*one).clone())),
        [] => {}
        all => {
            let ids: Vec<_> = all.iter().map(|one| one.id.to_string()).collect();
            return Err(Refusal::new(
                Cause::Usage,
                format!(
                    "{} open ones are called {name}: {}",
                    ids.len(),
                    ids.join(", ")
                ),
                "Name the one you mean by its ID",
            ));
        }
    }
    let past = called.into_iter().next().filter(|_| unknown.is_empty());
    past.map(Found::of_record)
        .ok_or_else(|| none(what, name, &unknown))
}

/// The snapshot or image that a server starts from. For the name of an image it is the newest one that is ready and
/// that counts, and never a plain server instead. One from which no server has worked counts only when the person
/// built it without a try, because an older one may work.
pub fn to_start_from(engine: &Engine, what: What, word: &str) -> Result<Record, Refusal> {
    if what != What::Image || word.parse::<RecordId>().is_ok() {
        return one(engine, what, word)?.on_record();
    }
    let mut all = engine.store.list(true)?.sound;
    all.retain(|record| {
        let kept = record.kept();
        record.owner == engine.node
            && record.name == word
            && kept.is_some_and(|kept| kept.what == what && kept.state == KeptState::Ready)
    });
    all.sort_by(|a, b| b.id.cmp(&a.id));
    let counts = |record: &&Record| {
        let built = record.kept().and_then(|kept| kept.built.as_ref());
        built.is_none_or(|built| built.is_tried || !built.needs_try)
    };
    all.iter().find(counts).cloned().ok_or_else(|| {
        if let Some(untried) = all.first() {
            return Refusal::new(
                Cause::NoImage,
                format!("No server from image {word} has worked yet, so its name does not stand for it"),
                format!(
                    "Build it again: anyrig image build {word}. To start from it all the same, name its ID: {}",
                    untried.id
                ),
            );
        }
        let (why, fix) = if engine.config.images.contains_key(word) {
            ("was not built yet, or is not ready", format!("Build it: anyrig image build {word}"))
        } else {
            (
                "is not in your list of images",
                format!("Add a table [images.{word}] to config.toml, then: anyrig image build {word}"),
            )
        };
        Refusal::new(Cause::NoImage, format!("Image {word} {why}"), fix)
    })
}

/// The image that the project's own file names. A start that says nothing else begins from it, on every screen alike.
pub fn of_project(engine: &Engine) -> Result<Option<Record>, Refusal> {
    let project = engine.config.project.as_ref();
    let image = project.and_then(|project| project.image.as_deref());
    image
        .map(|name| to_start_from(engine, What::Image, name))
        .transpose()
}

fn none(what: What, word: &str, unknown: &[String]) -> Refusal {
    let kind = what.word();
    let mut message = format!("There is no {kind} {word}");
    if !unknown.is_empty() {
        message.push_str(&format!(
            ". These cannot be read, and one of them may be it: {}",
            unknown.join(", ")
        ));
    }
    Refusal::new(
        Cause::NotFound,
        message,
        format!("See them with: anyrig {kind} ls"),
    )
}
