//! One bucket as Google describes it, and what a bucket costs.

use anyrig_provider_contract::{Bucket, Failure, FailureKind};
use anyrig_types::server::Capacity;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    GoogleCloud,
    call::{
        Again, Ask, Caller,
        lists::read_all,
        refused::{Refused, unreadable},
        words::encoded,
    },
    price::skus::{CLOUD_STORAGE, GIB_MONTH, Sku, single_where},
    server::labels::{self, Labels},
};

pub(crate) const STORAGE: &str = "storage.googleapis.com";
/// The words before the place in the price of a bucket in one region, such as `Standard Storage Frankfurt`.
const WORDS: &str = "Standard Storage ";
/// Those lie in several regions and cost more.
const WIDER: [&str; 3] = ["Dual-region", "Multi-region", "Dual-Region"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Found {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) location: String,
    pub(crate) time_created: Option<Timestamp>,
    pub(crate) metageneration: Option<String>,
    #[serde(default)]
    pub(crate) labels: Labels,
    #[serde(default)]
    pub(crate) iam_configuration: Access,
    pub(crate) lifecycle: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Access {
    public_access_prevention: Option<String>,
}

impl Found {
    /// Only the word that shuts the whole bucket is a proof. Without it a rule of the bucket or of a single
    /// object can open it, and nobody has looked at those.
    pub(crate) fn is_shut(&self) -> bool {
        self.iam_configuration.public_access_prevention.as_deref() == Some("enforced")
    }

    pub(crate) fn bucket(self) -> Bucket {
        Bucket {
            // A name is in the world only once while the bucket exists, and Google has no other ID.
            id: self.name.clone(),
            region: self.location.to_ascii_lowercase(),
            tag: labels::tag(&self.labels),
            made_at: self.time_created,
            is_public: self.is_shut().then_some(false),
            name: self.name,
        }
    }
}

/// The name of a bucket as a part of an address.
pub(crate) fn checked(bucket: &str) -> Result<&str, Failure> {
    let allowed = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
    };
    if (3..=222).contains(&bucket.len()) && bucket.bytes().all(allowed) && !bucket.contains("..") {
        return Ok(bucket);
    }
    let why = format!("{bucket:?} is no name of a bucket");
    Err(Failure::new(FailureKind::Unsupported, why))
}

impl Caller {
    pub(crate) async fn all_buckets(&self) -> Result<Vec<Bucket>, Refused> {
        let project = self.login.project().await?;
        let path = format!("/storage/v1/b?project={}&maxResults=500", encoded(project));
        let right = "storage.buckets.list";
        let mut all: Vec<Found> = Vec::new();
        let take = |page: &Value| read_all(&page["items"], right, &mut all);
        self.pages(STORAGE, &path, right, take).await?;
        Ok(all.into_iter().map(Found::bucket).collect())
    }

    pub(crate) async fn bucket(&self, bucket: &str) -> Result<Option<Found>, Refused> {
        let path = format!("/storage/v1/b/{}", checked(bucket)?);
        let right = "storage.buckets.get";
        match self.json(&Ask::get(STORAGE, path, right)).await {
            Ok(found) => {
                let found = Found::deserialize(found)
                    .map_err(|_| unreadable(right, "it has another shape"))?;
                Ok(Some(found))
            }
            Err(no) if no.is_missing() => Ok(None),
            Err(no) => Err(no),
        }
    }

    pub(crate) async fn there(&self, bucket: &str) -> Result<Found, Refused> {
        let found = self.bucket(bucket).await?;
        found.ok_or_else(|| {
            let why = format!("There is no bucket {bucket}");
            Failure::new(FailureKind::Unsupported, why).into()
        })
    }
}

impl Caller {
    pub(crate) async fn delete_in_storage(
        &self,
        path: String,
        right: &str,
        again: Again,
    ) -> Result<(), Failure> {
        let ask = Ask::send("DELETE", STORAGE, path, right, &Value::Null, again);
        match self.ask(&ask).await {
            Ok(_) => Ok(()),
            Err(no) if no.is_missing() => Ok(()),
            Err(no) => Err(no.into()),
        }
    }
}

impl GoogleCloud {
    /// A GiB for a month in a bucket of this region, in parts of a dollar.
    pub(crate) async fn storage_price(&self, region: &str) -> Result<Option<u64>, Refused> {
        let skus = self.caller.skus(CLOUD_STORAGE, region).await?;
        let is_it = |sku: &Sku| {
            sku.words.starts_with(WORDS) && !WIDER.iter().any(|word| sku.words.contains(word))
        };
        Ok(single_where(&skus, Capacity::OnDemand, is_it, GIB_MONTH))
    }
}
