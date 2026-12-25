//! Files into a bucket.

use std::{collections::BTreeMap, path::PathBuf};

use anyrig_access::{Errand, Found, Listing};
use anyrig_base::steps;
use anyrig_provider_contract::{Content, FailureKind, Link, Object, Way};
use anyrig_store::{BucketCopy, KnownFile, Pieces, Sent};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    words::count,
};

use super::{
    Copying, Done,
    links::{OPEN, PIECE, mark, pieces, runs, sum},
    stopped,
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
        let root = copying.carrier.place(&copying.path).await?;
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
        let sums = self.sums(copying, &root, &listing).await?;
        let known = self.store.known_files(&copying.bucket.id)?;
        let (mut items, mut same, mut others) = (Vec::new(), 0, Vec::new());
        for (found, (file, sha256)) in listing.files.into_iter().zip(sums) {
            let key = copying.key(&found.path)?;
            copying.is_beside_the_saves(&key)?;
            if let Some(object) = there.get(&key) {
                let its = (found.bytes, sha256.as_str());
                if is_known(known.get(&key), object, its, copying.server.as_ref()) {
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
        let traffic = &copying.traffic;
        let mut sent = Sent {
            // A server may have to read all of it back.
            bucket: match copying.server {
                Some(_) => traffic.from_bucket.costs(bytes),
                None => Usd::ZERO,
            },
            server: traffic.from_server.costs(bytes),
        };
        self.set_aside(copy, bytes, sent)?;
        steps::reached("keep.copy-counted");
        let back = self.send_items(copying, bucket, &copy.id, items).await?;
        sent.bucket = traffic.from_bucket.costs(back);
        Ok(Done {
            files,
            bytes,
            same,
            left_out: listing.secrets,
            sent,
            hides: traffic.from_server.hides(bytes) || traffic.from_bucket.hides(back),
        })
    }

    /// The hash of each file, with where it is.
    async fn sums(
        &self,
        copying: &Copying<'_>,
        root: &std::path::Path,
        listing: &Listing,
    ) -> Result<Vec<(PathBuf, String)>, Refusal> {
        let files = &listing.files;
        let paths = files.iter().map(|found| {
            if listing.is_file {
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

    /// Gives how many bytes the other side had to read back.
    async fn send_items(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &RecordId,
        items: Vec<Item>,
    ) -> Result<u64, Refusal> {
        let (mut files, mut bytes, mut back) = (0, 0, 0);
        let (large, small): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|one| one.found.bytes > PIECE);
        for run in runs(small, |one| one.found.bytes) {
            let work = async {
                let (mut errands, mut are_held) = (Vec::new(), true);
                for item in &run {
                    let (errand, is_held) = self.whole(bucket, item).await?;
                    errands.push(errand);
                    are_held &= is_held;
                }
                copying.carrier.run(&errands).await?;
                self.check(copying, bucket, &run, are_held).await
            };
            back += copying.unless_stopped(ARRIVED, work).await?;
            files += run.len() as u64;
            bytes += run.iter().map(|one| one.found.bytes).sum::<u64>();
            (copying.tell)(files, bytes);
        }
        for item in large {
            let tell = |more| (copying.tell)(files, bytes + more);
            let is_held = self.send_large(copying, bucket, copy, &item, tell).await?;
            files += 1;
            bytes += item.found.bytes;
            let check = self.check(copying, bucket, std::slice::from_ref(&item), is_held);
            back += copying.unless_stopped(ARRIVED, check).await?;
            (copying.tell)(files, bytes);
        }
        Ok(back)
    }

    /// An address to put one file behind, or one piece of it. It takes only what the other side said it has, where the
    /// provider can hold it to that. It says whether the provider holds the other side to the hash.
    async fn address(
        &self,
        bucket: &str,
        key: &str,
        piece: Option<(&str, u32)>,
        content: &Content,
    ) -> Result<(Link, bool), Refusal> {
        let (buckets, until) = (self.buckets()?, self.clock.now() + OPEN);
        match buckets.held_link(bucket, key, piece, content, until).await {
            Err(why) if why.kind == FailureKind::Unsupported => {}
            held => return Ok((held?, content.sha256.is_some())),
        }
        let link = match piece {
            Some((copy, number)) => buckets.piece(bucket, key, copy, number, until).await?,
            None => buckets.link(bucket, key, Way::Put, until).await?,
        };
        Ok((link, false))
    }

    /// How a file is sent in one, and whether the provider takes it only with its hash.
    async fn whole(&self, bucket: &str, item: &Item) -> Result<(Errand, bool), Refusal> {
        let content = Content {
            bytes: item.found.bytes,
            sha256: Some(item.sha256.clone()),
        };
        let (link, is_held) = self.address(bucket, &item.key, None, &content).await?;
        let errand = Errand::Put {
            file: item.file.clone(),
            part: None,
            link,
        };
        Ok((errand, is_held))
    }

    /// A large file in pieces. Where the provider takes none, it goes in one.
    ///
    /// Pieces of a file that never became whole bill like a file, and no list of the bucket shows them. So they are
    /// written down before the first one is sent, and whoever ends the copy drops them. No stop cuts off the two
    /// questions that begin them and make them one file.
    ///
    /// It says whether the provider took it only with its hash. Pieces never are: nobody has worked out the hash of
    /// each.
    async fn send_large(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        copy: &RecordId,
        item: &Item,
        tell: impl Fn(u64),
    ) -> Result<bool, Refusal> {
        if copying.asked.times() > 0 {
            return Err(stopped(ARRIVED));
        }
        let buckets = self.buckets()?;
        let id = match buckets.begin_pieces(bucket, &item.key).await {
            Ok(id) => id,
            Err(why) if why.kind == FailureKind::Unsupported => {
                let work = async {
                    let (errand, is_held) = self.whole(bucket, item).await?;
                    copying.carrier.run(&[errand]).await?;
                    Ok(is_held)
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
        self.store.write(|write| write.forget_pieces(&pieces))?;
        Ok(false)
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
                    link: self.address(bucket, &item.key, piece, &content).await?.0,
                });
            }
            for moved in copying.carrier.run(&errands).await? {
                marks.push(mark(moved)?);
            }
            tell(done);
        }
        Ok(marks)
    }

    /// Looks whether each file arrived whole and was not changed on its way, and remembers what is in it. What a
    /// server sent to a plain address can be something else than it had said, so then it is read back once. It gives
    /// how many bytes that were.
    async fn check(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        items: &[Item],
        are_held: bool,
    ) -> Result<u64, Refusal> {
        let by = copying.server.clone().filter(|_| !are_held);
        let mut arrived = Vec::new();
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
            arrived.push(object);
        }
        // After the list, so that a file that is put there in between has another time than the one written down.
        let mut back = 0;
        if by.is_some() {
            self.read_back(copying, bucket, items).await?;
            back = items.iter().map(|one| one.found.bytes).sum();
        }
        for (item, object) in items.iter().zip(arrived) {
            let Some(changed_at) = object.changed_at else {
                continue;
            };
            let file = KnownFile {
                key: item.key.clone(),
                bytes: object.bytes,
                changed_at,
                sha256: item.sha256.clone(),
                by: by.clone(),
            };
            self.store
                .write(|write| write.put_file(&copying.bucket.id, &file))?;
        }
        Ok(back)
    }

    /// Has the other side read these files out of the bucket again and compares their hashes with what it had said.
    ///
    /// It finds what broke on the way and what somebody else put there meanwhile. It is no proof against a server
    /// that lies twice, so its word counts for nobody else. Only this computer could prove more, and then every
    /// byte would come over its line, at the provider's price for traffic.
    async fn read_back(
        &self,
        copying: &Copying<'_>,
        bucket: &str,
        items: &[Item],
    ) -> Result<(), Refusal> {
        let mut errands = Vec::new();
        for item in items {
            let until = self.clock.now() + OPEN;
            let link = self.buckets()?;
            let link = link.link(bucket, &item.key, Way::Get, until).await?;
            errands.push(Errand::Check {
                file: item.file.clone(),
                bytes: item.found.bytes,
                link,
            });
        }
        let sums = copying.carrier.run(&errands).await?;
        for (at, item) in items.iter().enumerate() {
            if sum(sums.get(at))? != item.sha256 {
                return Err(broken(
                    &item.key,
                    "in the bucket is not the file that was to be sent, so it does not count as copied",
                ));
            }
        }
        Ok(())
    }
}

fn broken(key: &str, why: &str) -> Refusal {
    Refusal::new(
        Cause::CopyBroken,
        format!("{key} {why}"),
        "Copy it again with --replace",
    )
}

/// Whether the file in the bucket is the one that this copy would put there, with exactly this content. `server` is
/// the other side of the copy.
fn is_known(
    known: Option<&KnownFile>,
    object: &Object,
    (bytes, sha256): (u64, &str),
    server: Option<&RecordId>,
) -> bool {
    known.is_some_and(|known| {
        known.sha256 == sha256
            && known.bytes == bytes
            && known.is_still(object.bytes, object.changed_at)
            && (known.by.is_none() || known.by.as_ref() == server)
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
