//! Making a bucket that nobody else can read, finding those that are there, and deleting an empty one.

use anyrig_provider_contract::{Bucket, Failure, FailureKind, Label};
use jiff::{SignedDuration, Timestamp};

use super::{FRONT, Name, SAFE, WITHOUT, life, name_for, read, with_document};
use crate::{
    call::{Caller, known},
    refused::{Refused, nothing_made, unreadable},
    request::Call,
    tags, xml,
};

const PAGES: usize = 100;
/// The four locks that together keep the public out, whatever the account's own rules are.
const LOCKS: [&str; 4] = [
    "BlockPublicAcls",
    "IgnorePublicAcls",
    "BlockPublicPolicy",
    "RestrictPublicBuckets",
];
const LOOK_AT_LOCKS: &str = "s3:GetBucketPublicAccessBlock";
/// How often a new bucket is asked for while nobody knows whether it was made, and the time between.
pub(super) const TRIES: u32 = 3;
pub(super) const PAUSE: SignedDuration = SignedDuration::from_secs(3);

impl Caller {
    /// The buckets of anyrig in every region. It asks each for its tag and its locks, so it costs two more questions
    /// for each bucket.
    pub(super) async fn buckets(&self) -> Result<Vec<Bucket>, Refused> {
        let mut all = Vec::new();
        for (name, made_at) in self.names("us-east-1", ("prefix", FRONT)).await? {
            // One with another name was made by somebody else, although it begins like ours.
            if let Ok(own) = Name::read(&name) {
                all.extend(self.described(own, made_at).await?);
            }
        }
        Ok(all)
    }

    /// The buckets of the account in this region, whoever made them. Of one that anyrig did not name only its name is
    /// known, because nothing else is ever asked of it.
    pub(crate) async fn all_buckets(&self, region: &str) -> Result<Vec<Bucket>, Refused> {
        let mut all = Vec::new();
        for (name, made_at) in self.names(region, ("bucket-region", region)).await? {
            let own = Name::read(&name).ok();
            let described = match own {
                Some(own) => match self.described(own, made_at).await {
                    // The list needs one right, and a look into a bucket needs more.
                    Err(no) if no.failure.kind == FailureKind::NotAllowed => None,
                    answer => Some(answer?),
                },
                None => None,
            };
            let by_name = || {
                Some(Bucket {
                    id: name.clone(),
                    region: region.to_owned(),
                    tag: None,
                    made_at,
                    is_public: None,
                    name: name.clone(),
                })
            };
            all.extend(described.unwrap_or_else(by_name));
        }
        Ok(all)
    }

    /// `None` when somebody deleted it since the list was made.
    async fn described(
        &self,
        name: Name<'_>,
        made_at: Option<Timestamp>,
    ) -> Result<Option<Bucket>, Refused> {
        let (tag, is_locked) = match tokio::try_join!(self.tag_of(name), self.is_locked(name)) {
            Ok(said) => said,
            Err(no) if no.code == "NoSuchBucket" => return Ok(None),
            Err(other) => return Err(other),
        };
        Ok(Some(Bucket {
            id: name.whole.to_owned(),
            region: name.region.to_owned(),
            tag,
            made_at,
            // Without all four locks it may be open or not. That takes more to know.
            is_public: is_locked.then_some(false),
            name: name.whole.to_owned(),
        }))
    }

    /// The names that this question finds, each with the time when it was made. AWS takes a question about one region
    /// only there.
    async fn names(
        &self,
        region: &str,
        only: (&'static str, &str),
    ) -> Result<Vec<(String, Option<Timestamp>)>, Refused> {
        let right = "s3:ListAllMyBuckets";
        let mut all = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let host = format!("s3.{region}.amazonaws.com");
            let mut call = Call::new("GET", host, (region, "s3"), right);
            call.query = vec![
                (only.0, only.1.to_owned()),
                ("max-buckets", "1000".to_owned()),
            ];
            let token = next.iter().map(|next| ("continuation-token", next.clone()));
            call.query.extend(token);
            let answer = self.send(&call).await?;
            let after = read(&answer, right, "ListAllMyBucketsResult", |root| {
                let list = xml::child(root, "Buckets").ok_or("it has no Buckets")?;
                for one in xml::each(list, "Bucket") {
                    let name = xml::needed(one, "Name")?.to_owned();
                    let made_at = xml::text(one, "CreationDate");
                    all.push((name, made_at.and_then(|time| time.parse().ok())));
                }
                Ok(xml::text(root, "ContinuationToken").map(str::to_owned))
            })?;
            if after.is_none() {
                return Ok(all);
            }
            if after == next {
                return Err(unreadable(right, "the same page comes again"));
            }
            next = after;
        }
        Err(unreadable(right, "it never ends"))
    }

    async fn tag_of(&self, name: Name<'_>) -> Result<Option<anyrig_types::id::RecordId>, Refused> {
        let right = "s3:GetBucketTagging";
        let mut call = name.call("GET", right);
        call.query = vec![("tagging", String::new())];
        let answer = match self.send(&call).await {
            Ok(answer) => answer,
            Err(no) if no.code == "NoSuchTagSet" => return Ok(None),
            Err(other) => return Err(other),
        };
        read(&answer, right, "Tagging", |root| {
            let set = xml::child(root, "TagSet").ok_or("it has no TagSet")?;
            let mut tags = xml::each(set, "Tag");
            let tag = tags.find(|tag| xml::text(*tag, "Key") == Some(tags::KEPT));
            Ok(tag.and_then(|tag| xml::text(tag, "Value")?.parse().ok()))
        })
    }

    /// The bucket is given back only when AWS shows its four locks. When a later step fails it is deleted again,
    /// and when that fails too, the refusal says that it may be there.
    pub(super) async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        let region = known(region)?;
        if WITHOUT.contains(&region) {
            let why = format!("AWS gives an account no names of its own for buckets in {region}");
            return Err(Failure::new(FailureKind::WrongRegion, why));
        }
        let account = self.account().await.map_err(nothing_made)?;
        let whole = name_for(&label.tag, &account, region);
        let name = Name::read(&whole)?;
        self.create(name, label).await?;
        if let Err(refused) = self.close_it(name).await {
            let left = self.delete_empty(name).await.err();
            let Some(left) = left.filter(|left| left.code != "NoSuchBucket") else {
                return Err(refused.failure);
            };
            let why = format!(
                "The bucket {whole} is left, and nobody can say that it is private: {}. It could not be deleted: {}",
                refused.failure, left.failure
            );
            return Err(Failure::new(FailureKind::NoAnswer, why));
        }
        Ok(Bucket {
            id: whole.clone(),
            region: region.to_owned(),
            tag: Some(label.tag.clone()),
            made_at: Some(self.clock.now()),
            is_public: Some(false),
            name: whole,
        })
    }

    /// The tags come with the request that makes it, so there is no moment in which nobody could tell whose it is.
    ///
    /// The name is always the same for one record, so a lost answer is asked for again: AWS makes no second bucket and
    /// says that this one is there. A clear no counts only when no try before it may have made the bucket.
    async fn create(&self, name: Name<'_>, label: &Label) -> Result<(), Refused> {
        let mut document =
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">"
                .to_owned();
        // S3 takes the name of every region but its first one.
        if name.region != "us-east-1" {
            let place = format!("<LocationConstraint>{}</LocationConstraint>", name.region);
            document.push_str(&place);
        }
        document.push_str("<Tags>");
        for (key, value) in tags::of_kept(label) {
            document.push_str(&format!(
                "<Tag><Key>{key}</Key><Value>{}</Value></Tag>",
                xml::escaped(&value)
            ));
        }
        document.push_str("</Tags></CreateBucketConfiguration>");
        let mut call = with_document(name.call("PUT", "s3:CreateBucket"), &document);
        let own = ("x-amz-bucket-namespace", "account-regional".to_owned());
        call.headers.push(own);
        call.again = SAFE;
        let mut unclear: Option<Refused> = None;
        for _ in 0..TRIES {
            if unclear.is_some() {
                self.clock.sleep(PAUSE).await;
            }
            match self.send(&call).await {
                Ok(_) => return Ok(()),
                // From an earlier try of the same record. The steps after this one are done again.
                Err(no) if no.code == "BucketAlreadyOwnedByYou" => return Ok(()),
                Err(no) if unclear.is_none() && !no.any_may_have_happened() => return Err(no),
                Err(no) => unclear = Some(no),
            }
        }
        let last = unclear.map_or_else(String::new, |no| no.failure.message);
        let why = format!("The bucket {} may be there: {last}", name.whole);
        Err(Failure::new(FailureKind::NoAnswer, why).into())
    }

    async fn close_it(&self, name: Name<'_>) -> Result<(), Refused> {
        let locks: String = LOCKS
            .iter()
            .map(|lock| format!("<{lock}>true</{lock}>"))
            .collect();
        let document = format!(
            "<PublicAccessBlockConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{locks}\
             </PublicAccessBlockConfiguration>"
        );
        let mut call = with_document(name.call("PUT", "s3:PutBucketPublicAccessBlock"), &document);
        call.query = vec![("publicAccessBlock", String::new())];
        self.send(&call).await?;
        self.write_life(name, &life::Written::first()).await?;
        if self.is_locked(name).await? {
            return Ok(());
        }
        let why = format!(
            "AWS does not show that the bucket {} is private",
            name.whole
        );
        Err(Failure::new(FailureKind::NotSetUp, why).into())
    }

    /// Whether AWS shows all four locks.
    pub(super) async fn is_locked(&self, name: Name<'_>) -> Result<bool, Refused> {
        let mut call = name.call("GET", LOOK_AT_LOCKS);
        call.query = vec![("publicAccessBlock", String::new())];
        let answer = match self.send(&call).await {
            Ok(answer) => answer,
            Err(no) if no.code == "NoSuchPublicAccessBlockConfiguration" => return Ok(false),
            Err(other) => return Err(other),
        };
        let block = "PublicAccessBlockConfiguration";
        read(&answer, LOOK_AT_LOCKS, block, |root| {
            Ok(LOCKS
                .iter()
                .all(|lock| xml::text(root, lock) == Some("true")))
        })
    }

    /// Pieces of broken copies bill too and stand in no list of files, so they go first. But they go only from a
    /// bucket that is empty, because one that is not stays, and its copies go on.
    pub(super) async fn delete_bucket(&self, name: Name<'_>) -> Result<(), Failure> {
        let page = match self.objects(name, "", None, 1).await {
            Ok(page) => page,
            Err(no) if no.code == "NoSuchBucket" => return Ok(()),
            Err(other) => return Err(other.into()),
        };
        if !page.items.is_empty() {
            let why = format!("The bucket {} is not empty, so it stays", name.whole);
            return Err(
                Failure::new(FailureKind::Unsupported, why).with_fix("Delete what is in it first")
            );
        }
        self.drop_all_pieces(name).await?;
        match self.delete_empty(name).await {
            Err(no) if no.code != "NoSuchBucket" => Err(no.into()),
            _ => Ok(()),
        }
    }

    /// S3 itself refuses to delete one with something in it.
    async fn delete_empty(&self, name: Name<'_>) -> Result<(), Refused> {
        let mut call = name.call("DELETE", "s3:DeleteBucket");
        call.good = &[200, 204];
        self.send(&call).await.map(drop)
    }
}
