//! Making a bucket that nobody else can read, finding those that are there, and deleting an empty one.

use anyrig_provider_contract::{Bucket, Failure, FailureKind, Label};
use jiff::SignedDuration;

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
const TRIES: u32 = 3;
const PAUSE: SignedDuration = SignedDuration::from_secs(3);

impl Caller {
    /// The buckets of anyrig in every region. It asks each for its tag and its locks, so it costs two more questions
    /// for each bucket.
    pub(super) async fn buckets(&self) -> Result<Vec<Bucket>, Refused> {
        let right = "s3:ListAllMyBuckets";
        let mut all = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..PAGES {
            let host = "s3.us-east-1.amazonaws.com".to_owned();
            let mut call = Call::new("GET", host, ("us-east-1", "s3"), right);
            call.query = vec![
                ("prefix", FRONT.to_owned()),
                ("max-buckets", "1000".to_owned()),
            ];
            let token = next.iter().map(|next| ("continuation-token", next.clone()));
            call.query.extend(token);
            let answer = self.send(&call).await?;
            let (page, after) = read(&answer, right, "ListAllMyBucketsResult", |root| {
                let list = xml::child(root, "Buckets").ok_or("it has no Buckets")?;
                let mut page = Vec::new();
                for one in xml::each(list, "Bucket") {
                    let name = xml::needed(one, "Name")?.to_owned();
                    let made_at = xml::text(one, "CreationDate");
                    page.push((name, made_at.and_then(|time| time.parse().ok())));
                }
                let after = xml::text(root, "ContinuationToken").map(str::to_owned);
                Ok((page, after))
            })?;
            for (name, made_at) in page {
                // One with another name was made by somebody else, although it begins like ours.
                let Ok(own) = Name::read(&name) else { continue };
                let asked = tokio::try_join!(self.tag_of(own), self.is_locked(own));
                let (tag, is_locked) = match asked {
                    Ok(said) => said,
                    // Somebody deleted it since the list was made.
                    Err(no) if no.code == "NoSuchBucket" => continue,
                    Err(other) => return Err(other),
                };
                all.push(Bucket {
                    id: name.clone(),
                    region: own.region.to_owned(),
                    tag,
                    made_at,
                    // Without all four locks it may be open or not. That takes more to know.
                    is_public: is_locked.then_some(false),
                    name,
                });
            }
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
        self.write_life(name, &[life::Rule::unfinished()]).await?;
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
