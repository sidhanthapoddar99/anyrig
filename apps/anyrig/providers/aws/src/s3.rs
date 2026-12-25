//! Private buckets in the account's own namespace, where no other account can ever take a name.
//!
//! The name of a bucket of anyrig says everything that a request needs: its record, its account and its region. No
//! request ever goes to a bucket with another name, so a stranger's bucket is never emptied or deleted here.

mod bucket;
mod life;
mod link;
mod object;

use anyrig_http::Answer;
use anyrig_provider_contract::{
    AgeRule, Bucket, Buckets, Content, Failure, FailureKind, Label, Link, Object, Page, Way,
};
use anyrig_types::{id::RecordId, money::Usd};
use async_trait::async_trait;
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::Timestamp;
use roxmltree::{Document, Node};

use crate::{
    Aws,
    call::{Again, known},
    refused::{Refused, unreadable},
    request::Call,
    sign,
    xml::{self, Unreadable},
};

/// What stands at both ends of every name. AWS ends the names of an account's own namespace like this.
const FRONT: &str = "anyrig-";
const BACK: &str = "-an";
const LETTERS: usize = 8;
/// Two regions have no such namespace.
const WITHOUT: [&str; 2] = ["me-south-1", "me-central-1"];

/// A bucket that anyrig named: `anyrig-<8 letters>-<account>-<region>-an`.
#[derive(Clone, Copy, Debug)]
struct Name<'a> {
    whole: &'a str,
    region: &'a str,
}

impl<'a> Name<'a> {
    fn read(whole: &'a str) -> Result<Self, Failure> {
        let parts = || {
            let rest = whole.strip_prefix(FRONT)?.strip_suffix(BACK)?;
            let (letters, rest) = rest.split_once('-')?;
            let (account, region) = rest.split_once('-')?;
            let is_letters = letters.len() == LETTERS
                && letters
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
            let is_account =
                account.len() == 12 && account.bytes().all(|byte| byte.is_ascii_digit());
            (is_letters && is_account && known(region).is_ok()).then_some(Self { whole, region })
        };
        parts().ok_or_else(|| {
            let why = format!("{whole:?} is no bucket that anyrig made");
            Failure::new(FailureKind::Unsupported, why)
        })
    }

    fn host(self) -> String {
        format!("{}.s3.{}.amazonaws.com", self.whole, self.region)
    }

    /// A request to this bucket.
    fn call(self, method: &'static str, right: &'a str) -> Call<'a> {
        Call::new(method, self.host(), (self.region, "s3"), right)
    }
}

/// The same record always gives the same name, so a second try after a lost answer finds the first bucket and makes no
/// other one.
fn name_for(tag: &RecordId, account: &str, region: &str) -> String {
    let sum = sign::sum(tag.as_str().as_bytes());
    let letters = sign::hex(&sum.as_ref()[..LETTERS / 2]);
    format!("{FRONT}{letters}-{account}-{region}{BACK}")
}

/// A document that S3 takes, with the sum that covers it. S3 refuses it when it arrived changed.
fn with_document<'a>(mut call: Call<'a>, document: &str) -> Call<'a> {
    let sum = BASE64_STANDARD.encode(sign::sum(document.as_bytes()));
    call.headers.extend([
        ("content-type", "application/xml".to_owned()),
        ("x-amz-checksum-sha256", sum),
        ("x-amz-sdk-checksum-algorithm", "SHA256".to_owned()),
    ]);
    call.body = document.as_bytes().to_vec();
    call
}

/// What `read` finds in an answer that has to begin with this name.
fn read<T>(
    answer: &Answer,
    right: &str,
    name: &str,
    read: impl FnOnce(Node<'_, '_>) -> Result<T, Unreadable>,
) -> Result<T, Refused> {
    let text = std::str::from_utf8(&answer.body).map_err(|_| unreadable(right, "it is no text"))?;
    let found = Document::parse(text)
        .map_err(|e| e.to_string())
        .and_then(|document| read(xml::named(&document, name)?));
    found.map_err(|why| unreadable(right, &why))
}

#[async_trait]
impl Buckets for Aws {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        Ok(self.caller.buckets().await?)
    }

    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        self.caller.make_bucket(region, label).await
    }

    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure> {
        let name = Name::read(bucket)?;
        Ok(self.caller.objects(name, prefix, page, 1000).await?)
    }

    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let name = Name::read(bucket)?;
        self.caller.link(name, key, way, None, None, until).await
    }

    async fn held_link(
        &self,
        bucket: &str,
        key: &str,
        piece: Option<(&str, u32)>,
        content: &Content,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let name = Name::read(bucket)?;
        let content = Some(content);
        self.caller
            .link(name, key, Way::Put, piece, content, until)
            .await
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure> {
        self.caller.delete_object(Name::read(bucket)?, key).await
    }

    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure> {
        self.caller.delete_bucket(Name::read(bucket)?).await
    }

    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure> {
        let name = Name::read(bucket)?;
        match self.caller.objects(name, "", None, 1).await {
            Ok(_) => Ok(false),
            Err(no) if no.code == "NoSuchBucket" => Ok(true),
            Err(other) => Err(other.into()),
        }
    }

    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure> {
        let beside = self.caller.beside(&self.prices, region).await?;
        beside.bucket_gib_month.ok_or_else(|| {
            let why = format!("AWS's list has no clear price for a bucket in {region}");
            Failure::new(FailureKind::NoAnswer, why)
        })
    }

    async fn is_private(&self, bucket: &str) -> Result<bool, Failure> {
        Ok(self.caller.is_locked(Name::read(bucket)?).await?)
    }

    async fn delete_after(
        &self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        let name = Name::read(bucket)?;
        self.caller.delete_after(name, prefix, days).await
    }

    async fn begin_pieces(&self, bucket: &str, key: &str) -> Result<String, Failure> {
        Ok(self.caller.begin_pieces(Name::read(bucket)?, key).await?)
    }

    async fn piece(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        number: u32,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let piece = Some((copy, number));
        let name = Name::read(bucket)?;
        self.caller
            .link(name, key, Way::Put, piece, None, until)
            .await
    }

    async fn finish_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let name = Name::read(bucket)?;
        self.caller.finish_pieces(name, key, copy, marks).await
    }

    async fn drop_pieces(&self, bucket: &str, key: &str, copy: &str) -> Result<(), Failure> {
        Ok(self
            .caller
            .drop_pieces(Name::read(bucket)?, key, copy)
            .await?)
    }
}

/// Such a request twice is the same as once.
const SAFE: Again = Again::WhenBusy;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bucket_that_anyrig_named_is_ever_asked() {
        let tag = RecordId::from_parts(1, [7; 10]);
        let name = name_for(&tag, "123456789012", "eu-central-1");
        assert!(name.len() <= 63, "{name}");
        let read = Name::read(&name).expect("its own name");
        assert_eq!(read.region, "eu-central-1");
        assert_eq!(name, name_for(&tag, "123456789012", "eu-central-1"));
        for other in [
            "my-photos",
            "anyrig-",
            "anyrig-cache",
            "anyrig-0a1b2c3d-12345678901-eu-central-1-an",
            "anyrig-0a1b2c3d-123456789012-eu-central-1",
            "anyrig-0a1b2c3d-123456789012-evil.example/-an",
            "anyrig-0A1B2C3D-123456789012-eu-central-1-an",
        ] {
            assert!(Name::read(other).is_err(), "{other}");
        }
    }
}
