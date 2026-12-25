//! The files in the fake's buckets: how they come and go over signed addresses, whole or in pieces.

use std::{fs, path::Path};

use anyrig_provider_contract::{Content, Failure, FailureKind, Link, Object, Way};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{
    Cloud,
    keep::{Kind, Stored, no_such},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct File {
    pub(crate) key: String,
    pub(crate) bytes: u64,
    pub(super) changed_at: Timestamp,
    /// Its name in the folder with the contents.
    pub(crate) content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Pieces {
    pub(super) id: String,
    pub(super) key: String,
    /// The number of each, its size and its content.
    pub(super) all: Vec<(u32, u64, String)>,
}

/// An address that somebody was given.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Given {
    pub(crate) token: String,
    pub(crate) bucket: String,
    pub(crate) key: String,
    pub(crate) is_put: bool,
    pub(crate) until: Timestamp,
    /// The copy in pieces and the number of the piece.
    pub(crate) piece: Option<(String, u32)>,
    /// The only size and hash that it takes.
    #[serde(default)]
    pub(crate) held: Option<(u64, Option<String>)>,
    /// What comes in over it is not what was announced.
    #[serde(default)]
    pub(crate) is_another: bool,
}

impl Cloud {
    pub(crate) fn objects(&self, bucket: &str, prefix: &str) -> Result<Vec<Object>, Failure> {
        // Whoever knows its name can look into one that no list shows.
        let bucket = self.stored_any(bucket);
        let bucket = bucket.filter(|one| one.kind == Kind::Bucket);
        let bucket = bucket.ok_or_else(|| no_such("such bucket"))?;
        let its = bucket
            .files
            .iter()
            .filter(|file| file.key.starts_with(prefix));
        let mut objects: Vec<_> = its
            .map(|file| Object {
                key: file.key.clone(),
                bytes: file.bytes,
                changed_at: Some(file.changed_at),
            })
            .collect();
        objects.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(objects)
    }

    pub(crate) fn is_private(&mut self, bucket: &str) -> Result<bool, Failure> {
        self.stored_mut(bucket).map(|one| !one.is_public)
    }

    pub(crate) fn open_to_all(&mut self, id: &str) {
        self.stored_mut(id).expect("the bucket is there").is_public = true;
    }

    pub(crate) fn delete_object(&mut self, bucket: &str, key: &str) -> Result<(), Failure> {
        let now = self.now;
        let bucket = self.stored_mut(bucket)?;
        bucket.weigh(now);
        bucket.files.retain(|file| file.key != key);
        Ok(())
    }

    /// An address for one file, behind which somebody answers on this computer.
    pub(crate) fn link(
        &mut self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
        piece: Option<(String, u32)>,
        content: Option<&Content>,
    ) -> Result<Link, Failure> {
        self.stored_mut(bucket)?;
        let port = self.links_at.ok_or_else(|| {
            Failure::new(
                FailureKind::Unreachable,
                "fake: nobody answers for its links",
            )
        })?;
        let token = self.new_id("link");
        self.given.push(Given {
            token: token.clone(),
            bucket: bucket.to_owned(),
            key: key.to_owned(),
            is_put: way == Way::Put,
            until,
            piece,
            held: content.map(|content| (content.bytes, content.sha256.clone())),
            is_another: false,
        });
        Ok(Link {
            url: format!("http://127.0.0.1:{port}/{token}"),
            headers: vec![("x-fake-link".to_owned(), token)],
            until,
        })
    }

    /// Takes a file, or one piece of it. `content` is its name in the folder with the contents.
    pub(crate) fn take_in(
        &mut self,
        given: &Given,
        bytes: u64,
        content: String,
    ) -> Result<(), Failure> {
        let now = self.now;
        let bucket = self.stored_mut(&given.bucket)?;
        bucket.weigh(now);
        if let Some((copy, number)) = &given.piece {
            let copy = bucket.pieces.iter_mut().find(|one| one.id == *copy);
            let copy = copy.ok_or_else(|| no_such("copy in pieces"))?;
            copy.all.retain(|(one, ..)| one != number);
            copy.all.push((*number, bytes, content));
            return Ok(());
        }
        bucket.put(&given.key, bytes, content, now);
        Ok(())
    }

    pub(crate) fn begin_pieces(&mut self, bucket: &str, key: &str) -> Result<String, Failure> {
        let id = self.new_id("copy");
        self.stored_mut(bucket)?.pieces.push(Pieces {
            id: id.clone(),
            key: key.to_owned(),
            all: Vec::new(),
        });
        Ok(id)
    }

    pub(crate) fn finish_pieces(
        &mut self,
        contents: &Path,
        bucket: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let now = self.now;
        let bucket = self.stored_mut(bucket)?;
        let at = bucket.pieces.iter().position(|one| one.id == copy);
        let at = at.ok_or_else(|| no_such("copy in pieces"))?;
        let mut its = bucket.pieces[at].clone();
        its.all.sort_by_key(|(number, ..)| *number);
        let same = its.all.iter().map(|(.., content)| format!("\"{content}\""));
        if !same.eq(marks.iter().cloned()) {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                "fake: the marks do not name the pieces that came",
            ));
        }
        bucket.weigh(now);
        bucket.pieces.remove(at);
        let mut whole = Vec::new();
        for (.., content) in &its.all {
            whole.extend(fs::read(contents.join(content)).expect("the piece is there"));
            let _ = fs::remove_file(contents.join(content));
        }
        let content = format!("{copy}-whole");
        fs::write(contents.join(&content), &whole).expect("written");
        bucket.put(&its.key, whole.len() as u64, content, now);
        Ok(())
    }

    pub(crate) fn drop_pieces(&mut self, bucket: &str, copy: &str) -> Result<(), Failure> {
        let now = self.now;
        let bucket = self.stored_mut(bucket)?;
        bucket.weigh(now);
        bucket.pieces.retain(|one| one.id != copy);
        Ok(())
    }

    /// The address that was given last brings another file than was announced.
    pub(crate) fn swap_next(&mut self) {
        if let Some(last) = self.given.last_mut() {
            last.is_another = true;
        }
    }

    pub(crate) fn put_by_hand(&mut self, bucket: &str, key: &str, bytes: u64) -> String {
        let (now, content) = (self.now, self.new_id("by-hand"));
        let bucket = self.stored_mut(bucket).expect("the bucket is there");
        bucket.weigh(now);
        bucket.put(key, bytes, content.clone(), now);
        content
    }

    /// Each file of a bucket with the name of its content.
    pub(crate) fn contents_of(&mut self, bucket: &str) -> Vec<(String, String)> {
        let bucket = self.stored_mut(bucket).expect("the bucket is there");
        let files = bucket.files.iter();
        files
            .map(|file| (file.key.clone(), file.content.clone()))
            .collect()
    }

    /// How many copies in pieces nobody has finished or dropped. They bill.
    pub(crate) fn open_pieces(&self) -> usize {
        self.stored().map(|one| one.pieces.len()).sum()
    }
}

impl Stored {
    fn put(&mut self, key: &str, bytes: u64, content: String, now: Timestamp) {
        self.files.retain(|file| file.key != key);
        self.files.push(File {
            key: key.to_owned(),
            bytes,
            changed_at: now,
            content,
        });
    }
}
