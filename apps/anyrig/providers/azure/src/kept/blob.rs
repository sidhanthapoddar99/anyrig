//! Buckets. At Azure one is a container in a storage account.
//!
//! anyrig makes no storage account: its name is known to the whole world, and it outlives every server. A person
//! makes one and marks it with a tag, and anyrig makes its containers in there. The login is the person's own
//! and never the key of the account, because that one opens everything and never runs out.

mod life;
mod place;
mod sign;
mod work;

use anyrig_provider_contract::{
    AgeRule, Bucket, Buckets, Failure, FailureKind, Label, Link, Object, Page, Way,
};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    Azure,
    refused::Refused,
    value::{at, needed, text, time},
};

pub(crate) use sign::Signing;

const PREFIX: &str = "anyrig-";
/// The ID of a bucket: `<storage account>/<container>`. Both names go into a host and into paths.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    account: String,
    container: String,
}

impl Place {
    fn read(text: &str) -> Result<Self, Failure> {
        let is_low = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let found = text.split_once('/').filter(|(account, container)| {
            (3..=24).contains(&account.len())
                && account.bytes().all(is_low)
                && (3..=63).contains(&container.len())
                && container.bytes().all(|byte| is_low(byte) || byte == b'-')
        });
        let (account, container) = found.ok_or_else(|| {
            let why =
                format!("{text:?} is no bucket at Azure. One is <storage account>/<container>");
            Failure::new(FailureKind::Unsupported, why)
        })?;
        Ok(Self {
            account: account.to_owned(),
            container: container.to_owned(),
        })
    }

    fn text(&self) -> String {
        format!("{}/{}", self.account, self.container)
    }

    fn host(&self) -> String {
        format!("{}.blob.core.windows.net", self.account)
    }
}

/// The name of the container for this record. It takes no `_`.
fn container_for(tag: &RecordId) -> String {
    let id = tag.as_str();
    format!("{PREFIX}{}", id.strip_prefix("rec_").unwrap_or(id))
}

fn tag_in(container: &str) -> Option<RecordId> {
    format!("rec_{}", container.strip_prefix(PREFIX)?)
        .parse()
        .ok()
}

/// Whether anybody can read it. The account can forbid that for all of its containers.
fn is_public(account: &Value, container: &Value) -> Option<bool> {
    let allows = at(account, "properties/allowBlobPublicAccess").and_then(Value::as_bool);
    match (allows, text(container, "properties/publicAccess")) {
        (Some(false), _) | (_, Some("None")) => Some(false),
        (_, Some("Blob" | "Container")) => Some(true),
        _ => None,
    }
}

fn bucket(account: &Value, container: &Value) -> Result<Bucket, Refused> {
    let what = "show a bucket";
    let place = Place {
        account: needed(account, "name", what)?.to_owned(),
        container: needed(container, "name", what)?.to_owned(),
    };
    Ok(Bucket {
        id: place.text(),
        tag: tag_in(&place.container),
        // Azure says when it was last changed and not when it was made. Files in it do not change it.
        made_at: time(container, "properties/lastModifiedTime"),
        region: needed(account, "location", what)?.to_owned(),
        is_public: is_public(account, container),
        name: place.container,
    })
}

#[async_trait]
impl Buckets for Azure {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        self.caller.all_buckets(None).await
    }

    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        self.caller.new_bucket(region, label).await
    }

    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure> {
        let place = Place::read(bucket)?;
        self.caller.objects_in(&place, prefix, page, 1000).await
    }

    /// Nothing holds it to one content, so `held_link` stays unsupported: Azure compares what arrives with no SHA-256.
    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        self.caller
            .signed(&Place::read(bucket)?, key, way, until, "")
            .await
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure> {
        self.caller
            .drop_object(&Place::read(bucket)?, key, None)
            .await
    }

    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure> {
        self.caller.drop_bucket(&Place::read(bucket)?).await
    }

    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure> {
        Ok(self
            .caller
            .container(&Place::read(bucket)?)
            .await?
            .is_none())
    }

    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure> {
        Ok(self.caller.bucket_month(region).await?)
    }

    async fn is_private(&self, bucket: &str) -> Result<bool, Failure> {
        let found = self.caller.container(&Place::read(bucket)?).await?;
        Ok(
            found
                .is_some_and(|(account, container)| is_public(&account, &container) == Some(false)),
        )
    }

    async fn delete_after(
        &self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        self.caller
            .rule_by_age(&Place::read(bucket)?, prefix, days)
            .await
    }

    async fn begin_pieces(&self, bucket: &str, _key: &str) -> Result<String, Failure> {
        // Azure takes pieces without a start. The name keeps those of two copies apart.
        Place::read(bucket)?;
        work::new_copy()
    }

    async fn piece(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        number: u32,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let place = Place::read(bucket)?;
        let more = work::piece_query(copy, number)?;
        self.caller
            .signed(&place, key, Way::Put, until, &more)
            .await
    }

    async fn finish_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let place = Place::read(bucket)?;
        self.caller
            .join_pieces(&place, key, copy, marks.len())
            .await
    }

    async fn drop_pieces(&self, bucket: &str, key: &str, _copy: &str) -> Result<(), Failure> {
        self.caller.forget_pieces(&Place::read(bucket)?, key).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_bucket_names_no_other_host() {
        let place = Place::read("mine123/anyrig-runs").expect("a bucket");
        assert_eq!(place.host(), "mine123.blob.core.windows.net");
        for wrong in [
            "",
            "mine",
            "mine.example.com/runs",
            "Mine/runs",
            "mine/a/b",
            "mine/../x",
            "mi/runs",
        ] {
            assert!(Place::read(wrong).is_err(), "{wrong}");
        }
        let tag: RecordId = "rec_00000000000000000000000000".parse().expect("an ID");
        assert_eq!(tag_in(&container_for(&tag)), Some(tag));
    }

    #[test]
    fn a_bucket_is_private_only_when_azure_says_so() {
        let account = |allows: Value| json!({ "properties": { "allowBlobPublicAccess": allows } });
        let container = |access: Value| json!({ "properties": { "publicAccess": access } });
        assert_eq!(
            is_public(&account(json!(null)), &container(json!(null))),
            None
        );
        assert_eq!(
            is_public(&account(json!(true)), &container(json!("None"))),
            Some(false)
        );
        assert_eq!(
            is_public(&account(json!(false)), &container(json!("Blob"))),
            Some(false)
        );
        assert_eq!(
            is_public(&account(json!(null)), &container(json!("Blob"))),
            Some(true)
        );
    }
}
