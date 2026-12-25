//! Files out of a bucket.

use std::path::{Path, PathBuf};

use anyrig_access::{Errand, Moved, may_be_copied};
use anyrig_base::steps;
use anyrig_provider_contract::{Object, Way};
use anyrig_store::{BucketCopy, Sent};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};

use super::{
    Copying, Done,
    links::{OPEN, runs},
    stopped,
};
use crate::Keeping;

struct Item {
    /// Its path below the new folder.
    below: PathBuf,
    object: Object,
}

impl Keeping<'_> {
    pub(super) async fn fetch_all(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &mut BucketCopy,
    ) -> Result<Done, Refusal> {
        let (items, left_out, is_one) = self.wanted(copying, bucket).await?;
        let to = copying.carrier.place(&copying.path).await?;
        // It gets its name only when all of it is here, so nobody takes a half copy for a whole one.
        let beside = beside(&to, &copy.id)?;
        let (files, bytes) = (
            items.len() as u64,
            // A sum that begins at 0 again would pass every cap.
            (items.iter().map(|one| one.object.bytes)).fold(0, u64::saturating_add),
        );
        let leaves = copying.traffic.from_bucket;
        let sent = Sent {
            bucket: leaves.costs(bytes),
            server: Usd::ZERO,
        };
        if sent != Sent::default() {
            self.set_aside(copy, 0, sent)?;
            steps::reached("keep.fetch-counted");
        }
        let work = self.fetch_items(copying, bucket, items, &beside);
        let fetched = tokio::select! {
            fetched = work => fetched,
            () = copying.asked.reaches(1) => Err(stopped("Nothing was copied")),
        };
        steps::reached("keep.copy-fetched");
        let placed = match fetched {
            Ok(name) => {
                let from = if is_one {
                    beside.join(name)
                } else {
                    beside.clone()
                };
                copying
                    .carrier
                    .run(&[Errand::Place { from, to }])
                    .await
                    .map(drop)
            }
            Err(why) => Err(why),
        };
        if placed.is_err() || is_one {
            let dropped = copying.carrier.run(&[Errand::Drop(beside.clone())]).await;
            if let (Err(why), Err(_)) = (&placed, dropped) {
                return Err(Refusal::new(
                    why.cause,
                    format!(
                        "{}. What had come is still in {}",
                        why.message.trim_end_matches('.'),
                        beside.display()
                    ),
                    why.fix.clone(),
                ));
            }
        }
        placed?;
        Ok(Done {
            files,
            bytes,
            same: 0,
            left_out,
            sent,
            hides: leaves.hides(bytes),
        })
    }

    /// The files below the place, the names that are left out, and whether the place is one file.
    async fn wanted(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
    ) -> Result<(Vec<Item>, Vec<String>, bool), Refusal> {
        let prefix = &copying.prefix;
        let mut objects = Vec::new();
        self.each_file(bucket, prefix, |object| {
            objects.push(object);
            true
        })
        .await?;
        let whole = objects.iter().position(|object| object.key == *prefix);
        let is_one = whole.is_some();
        if let Some(at) = whole {
            objects = vec![objects.swap_remove(at)];
        }
        let (mut items, mut left_out) = (Vec::new(), Vec::new());
        for object in objects {
            let below = if is_one {
                object.key.rsplit('/').next()
            } else if prefix.is_empty() {
                Some(object.key.as_str())
            } else {
                // `data` finds `database` too, and that is another folder.
                object
                    .key
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.strip_prefix('/'))
            };
            // Some programs write an empty file for a folder.
            let Some(below) = below.filter(|below| !below.is_empty() && !below.ends_with('/'))
            else {
                continue;
            };
            let below = PathBuf::from(below);
            if may_be_copied(&below)? {
                items.push(Item { below, object });
            } else {
                left_out.push(object.key);
            }
        }
        if items.is_empty() {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("There is no file to copy in {}", copying.place()),
                format!(
                    "See what is in it: anyrig bucket show {}",
                    copying.bucket.name
                ),
            ));
        }
        Ok((items, left_out, is_one))
    }

    /// Fetches every file below `beside`, and gives the path of the first one there.
    async fn fetch_items(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        items: Vec<Item>,
        beside: &Path,
    ) -> Result<PathBuf, Refusal> {
        let known = self.store.known_files(&copying.bucket.id)?;
        let first = items
            .first()
            .map(|one| one.below.clone())
            .unwrap_or_default();
        let (mut files, mut bytes) = (0, 0);
        for run in runs(items, |one| one.object.bytes) {
            let mut errands = Vec::new();
            for item in &run {
                let until = self.clock.now() + OPEN;
                let key = &item.object.key;
                let link = self.buckets()?.link(bucket, key, Way::Get, until).await?;
                errands.push(Errand::Get {
                    file: beside.join(&item.below),
                    bytes: item.object.bytes,
                    link,
                });
            }
            let moved = copying.carrier.run(&errands).await?;
            for (item, moved) in run.iter().zip(moved) {
                let Some(Moved::Sum(sum)) = moved else {
                    return Err(Refusal::internal("The copy did not say what it fetched"));
                };
                let its = known
                    .get(&item.object.key)
                    .filter(|known| known.is_still(item.object.bytes, item.object.changed_at));
                if its.is_some_and(|known| known.sha256 != sum) {
                    return Err(Refusal::new(
                        Cause::CopyBroken,
                        format!("{} is not what was put into the bucket", item.object.key),
                        "Try again. If it stays, somebody else has changed it",
                    ));
                }
                files += 1;
                bytes += item.object.bytes;
            }
            (copying.tell)(files, bytes);
        }
        Ok(first)
    }
}

/// A new folder beside the place, so that giving it its name is one step on the same disk.
fn beside(to: &Path, id: &RecordId) -> Result<PathBuf, Refusal> {
    let name = to.file_name().ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            format!("{} names no new place", to.display()),
            "Name a file or folder that is not there yet",
        )
    })?;
    let mut new = std::ffi::OsString::from(".");
    new.push(name);
    new.push(format!(".{id}.anyrig"));
    Ok(to.with_file_name(new))
}
