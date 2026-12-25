//! How large a bucket is and what lies in it, and deleting files by their age.

use std::{collections::BTreeMap, future::Future, pin::Pin, task::Poll};

use anyrig_base::{kept_proof::KeptProof, steps};
use anyrig_provider_contract::{Failure, Object};
use anyrig_store::{KnownFile, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::{KeptState, SAVES, What},
    record::Record,
    words::clean,
};
use jiff::Timestamp;

use crate::{Keeping, delete::Files, kept_of, not_kept, seen::Seen};

/// A look by itself counts no more files than this, because each thousand is one paid question.
pub(crate) const MOST_FILES: u64 = 100_000;
/// So many files that stay are looked for. A sentence names one of them, and says whether there are more.
const NAMED: usize = 2;
/// How many files are deleted at the same time.
const AT_ONCE: usize = 16;

/// What lies below a place in a bucket.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    pub files: u64,
    pub bytes: u64,
    /// True when it was not counted to the end, so there is more.
    pub at_least: bool,
    pub oldest: Option<Timestamp>,
    pub newest: Option<Timestamp>,
    /// The files and bytes below each first folder. Those that lie in none stand under an empty name.
    pub by_folder: BTreeMap<String, (u64, u64)>,
}

impl Folder {
    fn add(&mut self, object: &Object, prefix: &str) {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(object.bytes);
        if let Some(at) = object.changed_at {
            self.oldest = Some(self.oldest.map_or(at, |oldest| oldest.min(at)));
            self.newest = Some(self.newest.map_or(at, |newest| newest.max(at)));
        }
        let below = object.key.strip_prefix(prefix).unwrap_or(&object.key);
        let below = below.trim_start_matches('/');
        let first = below.split_once('/').map_or("", |(first, _)| first);
        let sum = self.by_folder.entry(first.to_owned()).or_default();
        *sum = (sum.0 + 1, sum.1.saturating_add(object.bytes));
    }
}

impl Keeping<'_> {
    /// Goes through the files below `prefix`, page by page, until there are no more or `take` says that it is
    /// enough.
    pub(crate) async fn each_file(
        &self,
        bucket: &str,
        prefix: &str,
        mut take: impl FnMut(Object) -> bool,
    ) -> Result<(), Refusal> {
        let buckets = self.buckets()?;
        let mut page = None;
        loop {
            let its = buckets.objects(bucket, prefix, page.as_deref()).await?;
            for object in its.items {
                if !take(object) {
                    return Ok(());
                }
            }
            // The same word for the next page again would go on for ever.
            if its.next.is_none() || its.next == page {
                return Ok(());
            }
            page = its.next;
        }
    }

    /// What lies below `prefix`. It counts no more files than `most`.
    pub async fn look_into(
        &self,
        bucket: &str,
        prefix: &str,
        most: Option<u64>,
    ) -> Result<Folder, Refusal> {
        let mut folder = Folder::default();
        self.each_file(bucket, prefix, |object| {
            if most.is_some_and(|most| folder.files >= most) {
                folder.at_least = true;
                return false;
            }
            folder.add(&object, prefix);
            true
        })
        .await?;
        Ok(folder)
    }

    /// The bucket of this record and what lies below `prefix` in it now. A look at all of it is written down as its
    /// size.
    pub async fn show(&self, id: &RecordId, prefix: &str) -> Result<(Record, Folder), Refusal> {
        let _lock = self.lock(id)?;
        let Some(Row::Sound(record)) = self.read(id)? else {
            return Err(not_kept(id));
        };
        let mut record = *record;
        let bucket = self.usable_bucket(&record).await?;
        let asked_at = self.clock.now();
        let folder = self.look_into(&bucket, prefix, Some(MOST_FILES)).await?;
        if prefix.is_empty() && !folder.at_least {
            let seen = Seen {
                asked_at,
                bytes: folder.bytes,
                at_least: false,
            };
            self.write_size(&mut record, seen)?;
        }
        Ok((record, folder))
    }

    /// The provider's ID of a bucket that may be used now: it is ready, the login opens its account, and nobody
    /// else can read it. A bucket that somebody has opened gives and takes nothing until it is closed again.
    pub(crate) async fn usable_bucket(&self, record: &Record) -> Result<String, Refusal> {
        let id = ready_bucket(record)?;
        self.same_account(&record.account.account_id).await?;
        if self.buckets()?.is_private(&id).await? {
            return Ok(id);
        }
        Err(Refusal::new(
            Cause::NotPrivate,
            format!(
                "The provider does not show that bucket {} is closed to others",
                record.name
            ),
            format!("Close it in the provider's own console. It is called {id} there"),
        ))
    }

    /// The files below `prefix` that nobody has changed since `before`, for a person to look at.
    pub async fn older_than(
        &self,
        record: &Record,
        prefix: &str,
        before: Timestamp,
    ) -> Result<Vec<Object>, Refusal> {
        let bucket = self.usable_bucket(record).await?;
        let mut found = Vec::new();
        self.each_file(&bucket, prefix, |object| {
            // One whose time is not known may be new, so it stays.
            if object.changed_at.is_some_and(|at| at < before) {
                found.push(object);
            }
            true
        })
        .await?;
        Ok(found)
    }

    /// Deletes exactly these files. One that was changed since they were shown stays, and so does any new one. It
    /// gives how many were deleted, and how many bytes.
    pub async fn delete_files(
        &self,
        record: &Record,
        prefix: &str,
        files: &[Object],
    ) -> Result<(u64, u64), Refusal> {
        let bucket = self.usable_bucket(record).await?;
        let mut now = BTreeMap::new();
        self.each_file(&bucket, prefix, |object| {
            now.insert(object.key.clone(), object);
            true
        })
        .await?;
        let same: Vec<_> = files
            .iter()
            .filter(|shown| now.get(&shown.key) == Some(shown))
            .collect();
        steps::reached("keep.files-checked");
        self.delete_all(&bucket, same.iter().map(|one| one.key.as_str()))
            .await?;
        let bytes = same
            .iter()
            .fold(0_u64, |sum, one| sum.saturating_add(one.bytes));
        let _ = self.read_size(&mut record.clone(), &bucket).await;
        Ok((same.len() as u64, bytes))
    }

    /// Whether a file may go with its bucket.
    fn may_go(
        &self,
        id: &RecordId,
        files: Files,
    ) -> Result<impl Fn(&Object) -> bool + use<>, Refusal> {
        let known = match files {
            Files::Ours => self.store.known_files(id)?,
            Files::Stay | Files::Until(_) => BTreeMap::new(),
        };
        Ok(move |object: &Object| match files {
            Files::Stay => false,
            // One whose time is not known may have come later.
            Files::Until(moment) => object.changed_at.is_some_and(|at| at <= moment),
            Files::Ours => {
                let is_still = |known: &KnownFile| known.is_still(object.bytes, object.changed_at);
                object.key.starts_with(SAVES) || known.get(&object.key).is_some_and(is_still)
            }
        })
    }

    /// Refuses while a bucket holds a file that this computer did not copy there.
    pub(crate) async fn are_ours(&self, bucket: &str, proof: &KeptProof) -> Result<(), Refusal> {
        let may_go = self.may_go(&proof.kept, Files::Ours)?;
        let mut others = Vec::new();
        self.each_file(bucket, "", |object| {
            if !may_go(&object) {
                others.push(object.key);
            }
            // The rest would only be counted.
            others.len() < NAMED
        })
        .await?;
        stay(proof, Files::Ours, &others)
    }

    /// Deletes the files of a bucket that may go with it, and the pieces of those that never became whole. A file
    /// that may not go is left there and named, and then the bucket stays too.
    pub(crate) async fn empty(
        &self,
        bucket: &str,
        proof: &KeptProof,
        files: Files,
    ) -> Result<(), Refusal> {
        let id = &proof.kept;
        let may_go = self.may_go(id, files)?;
        for pieces in self.store.pieces_in(id)? {
            match self.drop_pieces(bucket, &pieces).await {
                // Those go with the bucket.
                Err(why) if why.cause == Cause::Unsupported => {}
                answer => answer?,
            }
        }
        loop {
            let (mut keys, mut others) = (Vec::new(), Vec::new());
            self.each_file(bucket, "", |object| {
                if may_go(&object) {
                    keys.push(object.key);
                } else if others.len() < NAMED {
                    others.push(object.key);
                }
                keys.len() < 1000
            })
            .await?;
            if keys.is_empty() {
                return stay(proof, files, &others);
            }
            let first = keys[0].clone();
            self.delete_all(bucket, keys.iter().map(String::as_str))
                .await?;
            // A file that a provider only says it deleted would be asked for again and again.
            let mut is_left = false;
            self.each_file(bucket, &first, |object| {
                is_left |= object.key == first;
                false
            })
            .await?;
            if is_left {
                return Err(Refusal::new(
                    Cause::CannotTell,
                    format!(
                        "The provider says that it deletes the files of {id}, and they are still there"
                    ),
                    "Try again in a few minutes. A rule of the bucket can also hold them back",
                ));
            }
        }
    }

    pub(crate) async fn delete_all(
        &self,
        bucket: &str,
        keys: impl Iterator<Item = &str>,
    ) -> Result<(), Refusal> {
        let buckets = self.buckets()?;
        let keys: Vec<_> = keys.collect();
        for some in keys.chunks(AT_ONCE) {
            let asked = some.iter().map(|key| buckets.delete_object(bucket, key));
            for answer in together(asked.collect()).await {
                answer?;
            }
        }
        Ok(())
    }
}

/// The refusal for a bucket that cannot go, because these files in it stay.
fn stay(proof: &KeptProof, files: Files, others: &[String]) -> Result<(), Refusal> {
    let Some(first) = others.first() else {
        return Ok(());
    };
    let more = if others.len() > 1 { " and more" } else { "" };
    let why = match files {
        Files::Ours => "that anyrig did not put there, or that somebody has changed since",
        Files::Stay | Files::Until(_) => "that nobody agreed to lose",
    };
    let name = clean(&proof.name);
    Err(Refusal::new(
        Cause::InTheWay,
        format!(
            "Bucket {name} holds a file {why}: {}{more}. It stays, and so does the bucket, which goes on costing money",
            clean(first)
        ),
        format!(
            "Look at the files: anyrig bucket show {name}. Then delete it with them, or move its date: \
             anyrig bucket keep {name}"
        ),
    ))
}

/// The provider's ID of a bucket that its record calls ready.
pub(crate) fn ready_bucket(record: &Record) -> Result<String, Refusal> {
    let kept = kept_of(record)?;
    let id = kept.provider_id.clone();
    id.filter(|_| kept.what == What::Bucket && kept.state == KeptState::Ready)
        .ok_or_else(|| {
            Refusal::new(
                Cause::NotHealthy,
                format!("{} is no bucket that is ready", record.name),
                "See how it stands: anyrig bucket ls",
            )
        })
}

type Asked<'a> = Pin<Box<dyn Future<Output = Result<(), Failure>> + Send + 'a>>;

/// The answers to several questions that are under way at the same time, in the order of the questions.
async fn together(mut asked: Vec<Asked<'_>>) -> Vec<Result<(), Failure>> {
    let mut answers: Vec<Option<Result<(), Failure>>> = asked.iter().map(|_| None).collect();
    std::future::poll_fn(move |context| {
        for (one, answer) in asked.iter_mut().zip(&mut answers) {
            if answer.is_none()
                && let Poll::Ready(its) = one.as_mut().poll(context)
            {
                *answer = Some(its);
            }
        }
        if answers.iter().any(Option::is_none) {
            return Poll::Pending;
        }
        Poll::Ready(answers.iter_mut().filter_map(Option::take).collect())
    })
    .await
}
