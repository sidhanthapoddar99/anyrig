//! Buckets of Cloud Storage. Each one that anyrig makes is closed to the public, keeps nothing that was deleted,
//! and carries the label of its record.
//!
//! A server reads or writes one object with a token that opens nothing else and ends within the hour. The
//! person's own token never leaves this computer.

use anyrig_provider_contract::{
    Bucket, Buckets, Failure, FailureKind, Label, Link, Object, Page, Way,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    GoogleCloud,
    call::{
        Again, Ask,
        lists::read_all,
        refused::{Refused, unreadable},
        words::{encoded, is_name},
    },
    kept::{
        bucket::{Found, STORAGE, checked},
        micros,
    },
    server::labels::{self, google_name},
};

#[derive(Deserialize)]
struct Listed {
    name: String,
    size: Option<String>,
    updated: Option<Timestamp>,
}

#[async_trait]
impl Buckets for GoogleCloud {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        Ok(self.caller.all_buckets().await?)
    }

    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        if !is_name(region) {
            let why = format!("{region:?} is no region of Google Cloud");
            return Err(Failure::new(FailureKind::WrongRegion, why));
        }
        let project = self.caller.login.project().await?;
        let name = google_name(&label.tag);
        let body = json!({
            "name": name,
            "location": region,
            "storageClass": "STANDARD",
            "labels": labels::kept(label),
            "iamConfiguration": {
                "publicAccessPrevention": "enforced",
                "uniformBucketLevelAccess": {"enabled": true},
            },
            // Google would keep every deleted file for a week, and bill for it.
            "softDeletePolicy": {"retentionDurationSeconds": "0"},
        });
        let right = "storage.buckets.create";
        let path = format!("/storage/v1/b?project={}", encoded(project));
        let ask = Ask::send("POST", STORAGE, path, right, &body, Again::WhenTooMany);
        let made = match self.caller.json(&ask).await {
            Ok(made) => made,
            // The name holds this record's ID, so one that is there already was made by an earlier try whose
            // answer was lost. Its label says so, and it is read like a new one.
            Err(no) if no.status == 409 => {
                let found = self.caller.there(&name).await?;
                if labels::tag(&found.labels).as_ref() != Some(&label.tag) || !found.is_shut() {
                    return Err(no.into());
                }
                return Ok(found.bucket());
            }
            Err(no) => return Err(no.into()),
        };
        let made = Found::deserialize(made)
            .map_err(|_| Failure::from(unreadable(right, "it has another shape")))?;
        if !made.is_shut() {
            let why = format!(
                "Google made the bucket {name}, but does not say that it is closed to the public"
            );
            return Err(Failure::new(FailureKind::NoAnswer, why).with_fix(format!(
                "Look at it, or delete it: gcloud storage buckets delete gs://{name} --project={project}"
            )));
        }
        Ok(made.bucket())
    }

    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure> {
        let mut path = format!(
            "/storage/v1/b/{}/o?maxResults=1000&prefix={}",
            checked(bucket)?,
            encoded(prefix)
        );
        if let Some(page) = page {
            path = format!("{path}&pageToken={}", encoded(page));
        }
        let right = "storage.objects.list";
        let said = self.caller.json(&Ask::get(STORAGE, path, right)).await?;
        let mut listed: Vec<Listed> = Vec::new();
        read_all(&said["items"], right, &mut listed)?;
        let object = |one: Listed| {
            let bytes = one.size.as_deref().and_then(|size| size.parse().ok());
            // A file whose size is not known would look like an empty one.
            let bytes = bytes.ok_or_else(|| unreadable(right, "a file in it has no size"))?;
            Ok(Object {
                key: one.name,
                bytes,
                changed_at: one.updated,
            })
        };
        let items = listed.into_iter().map(object);
        let next = said["nextPageToken"]
            .as_str()
            .filter(|next| !next.is_empty());
        Ok(Page {
            items: items.collect::<Result<_, Refused>>()?,
            next: next.map(str::to_owned),
        })
    }

    /// It ends when the token in it does, and that is what it says, also when a later time was asked for. A
    /// file that is there already is never written over.
    ///
    /// Nothing here holds it to one content, so `held_link` stays unsupported. Google can sign the size and the hash
    /// of a file, and only with the key of a service account. A person's login has none.
    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let mut link = self.narrow_link(bucket, key, way, until).await?;
        if way == Way::Put {
            let new = ("x-goog-if-generation-match".to_owned(), "0".to_owned());
            link.headers.push(new);
        }
        Ok(link)
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure> {
        let path = format!("/storage/v1/b/{}/o/{}", checked(bucket)?, encoded(key));
        self.caller
            .delete_in_storage(path, "storage.objects.delete", Again::SameTwice)
            .await
    }

    /// Google refuses to delete one that holds anything.
    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure> {
        let path = format!("/storage/v1/b/{}", checked(bucket)?);
        // Asked twice it could meet a new bucket of the same name.
        self.caller
            .delete_in_storage(path, "storage.buckets.delete", Again::WhenTooMany)
            .await
    }

    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure> {
        Ok(self.caller.bucket(bucket).await?.is_none())
    }

    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure> {
        let price = self.storage_price(region).await?;
        price.and_then(micros).ok_or_else(|| {
            let why = format!("Google's price list has no single price for a bucket in {region}");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    async fn is_private(&self, bucket: &str) -> Result<bool, Failure> {
        Ok(self.caller.there(bucket).await?.is_shut())
    }

    /// The bucket's other rules stay. Google changes nothing when somebody else changed the bucket in between.
    async fn delete_after(&self, bucket: &str, prefix: &str, days: u32) -> Result<(), Failure> {
        let found = self.caller.there(bucket).await?;
        let right = "storage.buckets.update";
        let was = found.metageneration.as_deref();
        let was = was.filter(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()));
        let was = was.ok_or_else(|| unreadable(right, "the bucket has no version"))?;
        let rules = found
            .lifecycle
            .as_ref()
            .and_then(|all| all["rule"].as_array());
        let mut rules = rules.cloned().unwrap_or_default();
        let new = |days: &Value| {
            json!({
                "action": {"type": "Delete"},
                "condition": {"age": days, "matchesPrefix": [prefix]},
            })
        };
        // An earlier rule of this very shape for the same files is replaced, and no other one.
        rules.retain(|rule| *rule != new(&rule["condition"]["age"]));
        rules.push(new(&json!(days)));
        let body = json!({"lifecycle": {"rule": rules}});
        let path = format!(
            "/storage/v1/b/{}?ifMetagenerationMatch={was}",
            checked(bucket)?
        );
        let ask = Ask::send("PATCH", STORAGE, path, right, &body, Again::WhenTooMany);
        self.caller.json(&ask).await?;
        Ok(())
    }

    async fn begin_pieces(&self, bucket: &str, key: &str) -> Result<String, Failure> {
        self.caller.begin_pieces(bucket, key).await
    }

    async fn piece(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        number: u32,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let mut link = self.narrow_link(bucket, key, Way::Put, until).await?;
        let query = format!("?partNumber={number}&uploadId={}", encoded(copy));
        link.url.push_str(&query);
        Ok(link)
    }

    async fn finish_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        self.caller.finish_pieces(bucket, key, copy, marks).await
    }

    async fn drop_pieces(&self, bucket: &str, key: &str, copy: &str) -> Result<(), Failure> {
        self.caller.drop_pieces(bucket, key, copy).await
    }
}
