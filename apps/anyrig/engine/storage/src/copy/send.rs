//! Files into a bucket.

use std::{collections::BTreeMap, path::PathBuf};

use anyrig_access::{Errand, Found};
use anyrig_base::steps;
use anyrig_provider_contract::{Content, FailureKind, Link, Object, Way};
use anyrig_store::{BucketCopy, KnownFile, Pieces};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::count,
};

use super::{
    Copying, Done,
    links::{OPEN, PIECE, mark, pieces, runs, sum},
    plain, stopped,
};
use crate::Keeping;

/// What a stop leaves.
const ARRIVED: &str = "Files that had arrived stay in the bucket";

/// One file on its way.
struct Item {
    file: PathBuf,
    key: String,
    found: Found,
    sha256: String,
}

impl Keeping<'_> {
    pub(super) async fn send_all(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &mut BucketCopy,
    ) -> Result<Done, Refusal> {
        let root = plain(&copying.path);
        let listing = copying.carrier.list(&root).await?;
        if listing.files.is_empty() {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("There is no file to copy in {}", copying.path.display()),
                "Name a folder with files in it. Files that may hold secrets are left out",
            ));
        }
        let mut there = BTreeMap::new();
        self.each_file(bucket, &copying.prefix, |object| {
            there.insert(object.key.clone(), object);
            true
        })
        .await?;
        let is_one = is_one_file(&root, &listing.files);
        let sums = self.sums(copying, &root, &listing.files, is_one).await?;
        let known = self.store.known_files(&copying.bucket.id)?;
        let (mut items, mut same, mut others) = (Vec::new(), 0, Vec::new());
        for (found, (file, sha256)) in listing.files.into_iter().zip(sums) {
            let key = copying.key(&found.path)?;
            if let Some(object) = there.get(&key) {
                if is_known(known.get(&key), object, found.bytes, &sha256) {
                    same += 1;
                    continue;
                }
                others.push(key.clone());
            }
            items.push(Item {
                file,
                key,
                found,
                sha256,
            });
        }
        if !others.is_empty() && !copying.replace {
            return Err(Refusal::new(
                Cause::InTheWay,
                format!(
                    "{} there already, and anyrig cannot tell that the content is the same: {}",
                    are(others.len()),
                    first(&others)
                ),
                "Name another place in the bucket, or replace them with --replace",
            ));
        }
        // A server says itself how large its files are, and a sum that begins at 0 again would pass every cap.
        let sizes = items.iter().map(|one| one.found.bytes);
        let (files, bytes) = (items.len() as u64, sizes.fold(0, u64::saturating_add));
        // What is replaced can stay beside the new one for a while, so nothing is taken off for it.
        self.set_aside(copy, bytes)?;
        steps::reached("keep.copy-counted");
        self.send_items(copying, bucket, &copy.id, items).await?;
        Ok(Done {
            files,
            bytes,
            same,
            left_out: listing.secrets,
        })
    }

    /// The hash of each file, with where it is.
    async fn sums(
        &self,
        copying: &Copying<'_>,
        root: &std::path::Path,
        files: &[Found],
        is_one: bool,
    ) -> Result<Vec<(PathBuf, String)>, Refusal> {
        let paths = files.iter().map(|found| {
            if is_one {
                root.to_owned()
            } else {
                root.join(&found.path)
            }
        });
        let paths: Vec<_> = paths.collect();
        let errands: Vec<_> = paths.iter().cloned().map(Errand::Sum).collect();
        let sums = copying.carrier.run(&errands).await?;
        let all = paths.into_iter().enumerate();
        all.map(|(at, path)| Ok((path, sum(sums.get(at))?)))
            .collect()
    }

    async fn send_items(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &RecordId,
        items: Vec<Item>,
    ) -> Result<(), Refusal> {
        let (mut files, mut bytes) = (0, 0);
        let (large, small): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|one| one.found.bytes > PIECE);
        for run in runs(small, |one| one.found.bytes) {
            let work = async {
                let mut errands = Vec::new();
                for item in &run {
                    errands.push(self.whole(bucket, item).await?);
                }
                copying.carrier.run(&errands).await?;
                self.check(copying, bucket, &run).await
            };
            copying.unless_stopped(ARRIVED, work).await?;
            files += run.len() as u64;
            bytes += run.iter().map(|one| one.found.bytes).sum::<u64>();
            (copying.tell)(files, bytes);
        }
        for item in large {
            self.send_large(copying, bucket, copy, &item, |more| {
                (copying.tell)(files, bytes + more);
            })
            .await?;
            files += 1;
            bytes += item.found.bytes;
            let check = self.check(copying, bucket, std::slice::from_ref(&item));
            copying.unless_stopped(ARRIVED, check).await?;
            (copying.tell)(files, bytes);
        }
        Ok(())
    }

    /// An address to put one file behind, or one piece of it. It takes only what the other side said it has, where the
    /// provider can hold it to that.
    async fn address(
        &self,
        bucket: &str,
        key: &str,
        piece: Option<(&str, u32)>,
        content: &Content,
    ) -> Result<Link, Refusal> {
        let (buckets, until) = (self.buckets()?, self.clock.now() + OPEN);
        match buckets.held_link(bucket, key, piece, content, until).await {
            Err(why) if why.kind == FailureKind::Unsupported => {}
            held => return Ok(held?),
        }
        Ok(match piece {
            Some((copy, number)) => buckets.piece(bucket, key, copy, number, until).await?,
            None => buckets.link(bucket, key, Way::Put, until).await?,
        })
    }

    async fn whole(&self, bucket: &str, item: &Item) -> Result<Errand, Refusal> {
        let content = Content {
            bytes: item.found.bytes,
            sha256: Some(item.sha256.clone()),
        };
        Ok(Errand::Put {
            file: item.file.clone(),
            part: None,
            link: self.address(bucket, &item.key, None, &content).await?,
        })
    }

    /// A large file in pieces. Where the provider takes none, it goes in one.
    ///
    /// Pieces of a file that never became whole bill like a file, and no list of the bucket shows them. So they are
    /// written down before the first one is sent, and whoever ends the copy drops them. No stop cuts off the two
    /// questions that begin them and make them one file.
    async fn send_large(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &RecordId,
        item: &Item,
        tell: impl Fn(u64),
    ) -> Result<(), Refusal> {
        if copying.asked.times() > 0 {
            return Err(stopped(ARRIVED));
        }
        let buckets = self.buckets()?;
        let id = match buckets.begin_pieces(bucket, &item.key).await {
            Ok(id) => id,
            Err(why) if why.kind == FailureKind::Unsupported => {
                let work = async {
                    let errand = self.whole(bucket, item).await?;
                    copying.carrier.run(&[errand]).await.map(drop)
                };
                return copying.unless_stopped(ARRIVED, work).await;
            }
            Err(why) => return Err(why.into()),
        };
        let pieces = Pieces {
            copy: copy.clone(),
            bucket: copying.bucket.id.clone(),
            key: item.key.clone(),
            id,
        };
        if let Err(why) = self.store.write(|write| write.put_pieces(&pieces)) {
            // Nobody would find them later.
            let _ = self.drop_pieces(bucket, &pieces).await;
            return Err(why);
        }
        steps::reached("keep.pieces-begun");
        let work = self.send_pieces(copying, bucket, &pieces.id, item, tell);
        let marks = copying
            .unless_stopped("The last file had not arrived whole", work)
            .await?;
        buckets
            .finish_pieces(bucket, &item.key, &pieces.id, &marks)
            .await?;
        steps::reached("keep.pieces-joined");
        self.store.write(|write| write.forget_pieces(&pieces))
    }

    /// Sends every piece of a file, and gives the provider's mark of each.
    async fn send_pieces(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        id: &str,
        item: &Item,
        tell: impl Fn(u64),
    ) -> Result<Vec<String>, Refusal> {
        let all = item.found.bytes;
        let mut marks = Vec::new();
        let mut number = 0;
        for run in runs(pieces(all), |(_, many)| many << 20) {
            let mut errands = Vec::new();
            let mut done = 0;
            for (at, many) in run {
                number += 1;
                done = all.min((at + many) << 20);
                let content = Content {
                    bytes: done - (at << 20),
                    sha256: None,
                };
                let piece = Some((id, number));
                errands.push(Errand::Put {
                    file: item.file.clone(),
                    part: Some((at, many)),
                    link: self.address(bucket, &item.key, piece, &content).await?,
                });
            }
            for moved in copying.carrier.run(&errands).await? {
                marks.push(mark(moved)?);
            }
            tell(done);
        }
        Ok(marks)
    }

    /// Looks whether each file arrived whole and was not changed on its way, and remembers what is in it.
    async fn check(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        items: &[Item],
    ) -> Result<(), Refusal> {
        let broken = |key: &str, why: &str| {
            Refusal::new(
                Cause::CopyBroken,
                format!("{key} {why}"),
                "Copy it again with --replace",
            )
        };
        for item in items {
            let now = copying.carrier.list(&item.file).await?;
            let is_same = now.files.first().is_some_and(|now| {
                now.changed == item.found.changed && now.bytes == item.found.bytes
            });
            if !is_same {
                return Err(broken(&item.key, "was changed while it was copied"));
            }
            let mut object = None;
            self.each_file(bucket, &item.key, |one| {
                if one.key == item.key {
                    object = Some(one);
                }
                object.is_none()
            })
            .await?;
            let object = object.filter(|one| one.bytes == item.found.bytes);
            let Some(object) = object else {
                return Err(broken(&item.key, "is not whole in the bucket"));
            };
            if let Some(changed_at) = object.changed_at {
                let file = KnownFile {
                    key: item.key.clone(),
                    bytes: object.bytes,
                    changed_at,
                    sha256: item.sha256.clone(),
                };
                self.store
                    .write(|write| write.put_file(&copying.bucket.id, &file))?;
            }
        }
        Ok(())
    }
}

/// Whether the one that was asked about is a file and no folder: then its path is its own name.
fn is_one_file(root: &std::path::Path, files: &[Found]) -> bool {
    matches!(files, [one] if root.file_name() == Some(one.path.as_os_str()))
}

/// Whether the file in the bucket is the one that this computer put there, with exactly this content. The database
/// keeps a time in milliseconds.
fn is_known(known: Option<&KnownFile>, object: &Object, bytes: u64, sha256: &str) -> bool {
    known.is_some_and(|known| {
        let at = object.changed_at.map(jiff::Timestamp::as_millisecond);
        known.sha256 == sha256
            && known.bytes == bytes
            && object.bytes == bytes
            && at == Some(known.changed_at.as_millisecond())
    })
}

fn are(many: usize) -> String {
    let are = if many == 1 { "is" } else { "are" };
    format!("{} {are}", count(many, "file"))
}

/// The first few names, for a sentence.
fn first(names: &[String]) -> String {
    let mut text = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > 3 {
        text.push_str(" and more");
    }
    text
}
