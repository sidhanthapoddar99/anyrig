//! What stays at a provider without a server: buckets, snapshots, images and container images. Each of them
//! bills until somebody deletes it, so each one that anyrig makes carries the tag of its record.

use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::Timestamp;

use crate::{AgeRule, Failure, FailureKind, Seen, Thing};

/// What everything that is made here gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub tag: RecordId,
    pub name: String,
    pub project: Option<String>,
    /// The day on which anyrig asks to delete it. Nothing deletes it by itself.
    pub until: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    /// The provider's own ID, which is not used twice while the bucket exists.
    pub id: String,
    pub name: String,
    pub region: String,
    pub tag: Option<RecordId>,
    pub made_at: Option<Timestamp>,
    /// Whether anybody on the internet can read it. `None` when the provider does not say it.
    pub is_public: Option<bool>,
}

impl Bucket {
    /// The bucket in the list of everything that can cost money. What a person wants to know of it first is whether
    /// others can read it.
    pub fn seen(self) -> Seen {
        let state = match self.is_public {
            Some(true) => "open to the public",
            Some(false) => "closed to the public",
            None => "may be open to the public",
        };
        Seen {
            tag: self.tag,
            name: Some(self.name),
            started_at: self.made_at,
            ..Seen::bare(Thing::Bucket, self.id, state)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub key: String,
    pub bytes: u64,
    pub changed_at: Option<Timestamp>,
}

/// One page of a long list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// What to ask with for the next page.
    pub next: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Get,
    Put,
}

/// What exactly somebody may put behind an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub bytes: u64,
    /// The SHA-256 of all of it, in small hex letters. `None` for a piece, because nobody has worked out its own.
    pub sha256: Option<String>,
}

/// An address that reads or writes exactly one object until a time, so that a server needs no login. Whoever
/// has it can use it, so it is never written into a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub until: Timestamp,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Link");
        shown.field("until", &self.until).finish_non_exhaustive()
    }
}

#[async_trait]
pub trait Buckets: Send + Sync {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure>;
    /// Closed to the public, whatever the account's own setting is.
    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure>;
    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure>;
    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure>;
    /// An address to put exactly this content behind, and nothing of another size or with another hash: a whole
    /// file, or the piece of a copy with this number. A server is asked for its files and can lie, and a plain
    /// address would let it send more than was counted, or something else until the address ends.
    ///
    /// The headers of the link hold what the sender would not send by itself. The length is none of them, because
    /// every sender writes it.
    async fn held_link(
        &self,
        _bucket: &str,
        _key: &str,
        _piece: Option<(&str, u32)>,
        _content: &Content,
        _until: Timestamp,
    ) -> Result<Link, Failure> {
        Err(not_here("hold an address to one content"))
    }
    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure>;
    /// Only an empty one.
    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure>;
    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure>;
    /// For a GiB and a month.
    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure>;
    /// True only when the provider shows that nobody without a login can read it.
    async fn is_private(&self, bucket: &str) -> Result<bool, Failure>;
    /// Lets the provider delete what lies below this prefix so many days after it came, and nothing else. It reads the
    /// rules first and writes only when something is not so, because every look asks for it. Then it reads them back.
    ///
    /// A rule of anyrig's that reaches further is taken away, because it would delete a person's files. A rule that
    /// anyrig did not write stays as it is, and the answer names it when it deletes something there sooner.
    async fn delete_after(
        &self,
        _bucket: &str,
        _prefix: &str,
        _days: u32,
    ) -> Result<AgeRule, Failure> {
        Err(not_here("delete files of a bucket by their age"))
    }
    /// The start of a copy in pieces, for a file that one link cannot take. Its answer names the copy.
    ///
    /// anyrig drops the pieces of a copy that broke. When this answer is lost, nobody can name them, so the bucket
    /// needs a rule of the provider before the first piece, which drops what nobody finished after a day or so.
    async fn begin_pieces(&self, _bucket: &str, _key: &str) -> Result<String, Failure> {
        Err(not_here("take a file in pieces"))
    }
    /// The link for one piece. The first one has the number 1.
    async fn piece(
        &self,
        _bucket: &str,
        _key: &str,
        _copy: &str,
        _number: u32,
        _until: Timestamp,
    ) -> Result<Link, Failure> {
        Err(not_here("take a file in pieces"))
    }
    /// Makes one object of the pieces, from the mark that the provider gave for each, in their order.
    async fn finish_pieces(
        &self,
        _bucket: &str,
        _key: &str,
        _copy: &str,
        _marks: &[String],
    ) -> Result<(), Failure> {
        Err(not_here("take a file in pieces"))
    }
    /// Takes back what came so far, because pieces of a broken copy bill too. Pieces that are gone already, or that
    /// are one file by now, are no error. `Unsupported` where only time takes them away, within a week.
    async fn drop_pieces(&self, _bucket: &str, _key: &str, _copy: &str) -> Result<(), Failure> {
        Err(not_here("take a file in pieces"))
    }
}

fn not_here(what: &str) -> Failure {
    Failure::new(
        FailureKind::Unsupported,
        format!("The provider cannot {what}"),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeptKind {
    Snapshot,
    Image,
}

/// A snapshot or an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub kind: KeptKind,
    pub id: String,
    pub name: Option<String>,
    pub region: String,
    pub tag: Option<RecordId>,
    pub made_at: Option<Timestamp>,
    pub bytes: Option<u64>,
    /// False while the provider still works on it. A server cannot start from it before.
    pub is_ready: bool,
    /// Whether the provider has given up making it. It is never ready then, and it can bill all the same.
    pub has_failed: bool,
    /// Whether anybody outside the account can use it. `None` when the provider does not say it.
    pub is_public: Option<bool>,
    /// What it is made of and what bills on its own, such as the snapshots below an image.
    pub parts: Vec<String>,
}

impl Kept {
    /// The same in the list of everything that can cost money.
    pub fn seen(self) -> Seen {
        let thing = match self.kind {
            KeptKind::Snapshot => Thing::Snapshot,
            KeptKind::Image => Thing::Image,
        };
        let state = match (self.has_failed, self.is_public, self.is_ready) {
            (true, ..) => "failed",
            (_, Some(true), _) => "open to the public",
            (_, _, true) => "ready",
            _ => "being made",
        };
        Seen {
            tag: self.tag,
            name: self.name,
            started_at: self.made_at,
            bytes: self.bytes,
            ..Seen::bare(thing, self.id, state)
        }
    }
}

#[async_trait]
pub trait Images: Send + Sync {
    /// From the disks of this server, which goes on running. It returns only when nothing that the server writes from
    /// then on gets into the copy, because anyrig takes the server's own end out of its disk for that long.
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure>;
    /// Those of this account only.
    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure>;
    async fn delete_kept(&self, id: &str, parts: &[String]) -> Result<(), Failure>;
    async fn kept_is_gone(
        &self,
        id: &str,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Failure>;
    /// For a GiB and a month.
    async fn kept_price(&self, region: &str) -> Result<Usd, Failure>;
}

/// A login for a container registry that ends by itself. It goes to the server over ssh and into no file here.
#[derive(Clone, PartialEq, Eq)]
pub struct RegistryLogin {
    pub registry: String,
    pub user: String,
    pub password: String,
    pub until: Option<Timestamp>,
}

impl std::fmt::Debug for RegistryLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("RegistryLogin");
        shown
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerImage {
    pub repository: String,
    pub digest: String,
    pub tags: Vec<String>,
    pub bytes: Option<u64>,
    pub pushed_at: Option<Timestamp>,
}

#[async_trait]
pub trait Registry: Send + Sync {
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure>;
    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure>;
}
