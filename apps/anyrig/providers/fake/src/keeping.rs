//! The buckets, disks and container images of the fake, behind the interface that every provider fills in.

use std::path::PathBuf;

use anyrig_provider_contract::{
    AgeRule, Bucket, Buckets, ContainerImage, Content, Failure, FailureKind, Images, Kept,
    KeptKind, Label, Link, Object, Page, Registry, RegistryLogin, Way,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use crate::{Fake, KEPT_PRICE, Operation, REGION, Trouble};

/// So few files stand on one page that a test sees the second one.
const PAGE: usize = 10;

fn wrong_region(region: &str) -> Failure {
    Failure::new(
        FailureKind::WrongRegion,
        format!("fake: there is no region {region}"),
    )
}

/// When an address ends.
fn until_when(trouble: Option<Trouble>, now: Timestamp, asked: Timestamp) -> Timestamp {
    if trouble == Some(Trouble::RunsOut) {
        now
    } else {
        asked
    }
}

impl Fake {
    /// The folder that the cloud's file lies in.
    pub(crate) fn beside(&self) -> PathBuf {
        self.file
            .parent()
            .expect("the folder of the cloud")
            .to_owned()
    }

    /// Where the contents of the files in its buckets lie.
    pub(crate) fn contents(&self) -> PathBuf {
        self.beside().join("fake-contents")
    }

    async fn price(&self, region: &str) -> Result<Usd, Failure> {
        let trouble = self
            .call(Operation::KeptPrice, |_, trouble| trouble)
            .await?;
        if region != REGION {
            return Err(wrong_region(region));
        }
        match trouble {
            Some(Trouble::NoPrice) => Err(Failure::new(
                FailureKind::NoAnswer,
                "fake: the price list does not name it",
            )),
            Some(Trouble::FreeOfCharge) => Ok(Usd::ZERO),
            _ => Ok(KEPT_PRICE),
        }
    }
}

#[async_trait]
impl Buckets for Fake {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        self.call(Operation::LookKept, |cloud, _| cloud.buckets())
            .await
    }

    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        if region != REGION {
            return Err(wrong_region(region));
        }
        self.call(Operation::Keep, |cloud, trouble| {
            cloud.make_bucket(label, trouble)
        })
        .await
    }

    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure> {
        let all = self
            .call(Operation::LookKept, |cloud, _| {
                cloud.objects(bucket, prefix)
            })
            .await??;
        // The next page begins behind this name, as at a real provider, so a deleted file moves no other one.
        let mut rest = all
            .into_iter()
            .filter(|one| page.is_none_or(|page| one.key.as_str() > page));
        let items: Vec<_> = rest.by_ref().take(PAGE).collect();
        let next = rest
            .next()
            .and_then(|_| items.last().map(|one| one.key.clone()));
        Ok(Page { items, next })
    }

    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        self.call(Operation::FileLink, |cloud, trouble| {
            let until = until_when(trouble, cloud.now, until);
            let link = cloud.link(bucket, key, way, until, None, None);
            if trouble == Some(Trouble::AnotherFile) {
                cloud.swap_next();
            }
            link
        })
        .await?
    }

    async fn held_link(
        &self,
        bucket: &str,
        key: &str,
        piece: Option<(&str, u32)>,
        content: &Content,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let piece = piece.map(|(copy, number)| (copy.to_owned(), number));
        if self.with(|cloud| cloud.holds_none) {
            return Err(Failure::new(
                FailureKind::Unsupported,
                "fake: an address takes whatever comes",
            ));
        }
        self.call(Operation::FileLink, |cloud, trouble| {
            let until = until_when(trouble, cloud.now, until);
            let link = cloud.link(bucket, key, Way::Put, until, piece, Some(content));
            if trouble == Some(Trouble::AnotherFile) {
                cloud.swap_next();
            }
            link
        })
        .await?
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure> {
        self.call(Operation::DeleteObject, |cloud, _| {
            cloud.delete_object(bucket, key)
        })
        .await?
    }

    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure> {
        self.call(Operation::DeleteKept, |cloud, trouble| {
            cloud.delete_stored(bucket, trouble)
        })
        .await?
    }

    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure> {
        self.call(Operation::KeptIsGone, |cloud, _| {
            cloud.stored_is_gone(bucket)
        })
        .await
    }

    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure> {
        self.price(region).await
    }

    async fn is_private(&self, bucket: &str) -> Result<bool, Failure> {
        self.call(Operation::IsPrivate, |cloud, _| cloud.is_private(bucket))
            .await?
    }

    async fn delete_after(
        &self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        self.call(Operation::DeleteAfter, |cloud, _| {
            cloud.delete_after(bucket, prefix, days)
        })
        .await?
    }

    async fn begin_pieces(&self, bucket: &str, key: &str) -> Result<String, Failure> {
        self.call(Operation::FileLink, |cloud, _| {
            cloud.begin_pieces(bucket, key)
        })
        .await?
    }

    async fn piece(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        number: u32,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        let piece = Some((copy.to_owned(), number));
        self.call(Operation::FileLink, |cloud, trouble| {
            let until = until_when(trouble, cloud.now, until);
            let link = cloud.link(bucket, key, Way::Put, until, piece, None);
            if trouble == Some(Trouble::AnotherFile) {
                cloud.swap_next();
            }
            link
        })
        .await?
    }

    async fn finish_pieces(
        &self,
        bucket: &str,
        _key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        let contents = self.contents();
        self.call(Operation::FileLink, |cloud, _| {
            cloud.finish_pieces(&contents, bucket, copy, marks)
        })
        .await?
    }

    async fn drop_pieces(&self, bucket: &str, _key: &str, copy: &str) -> Result<(), Failure> {
        self.call(Operation::FileLink, |cloud, _| {
            cloud.drop_pieces(bucket, copy)
        })
        .await?
    }
}

#[async_trait]
impl Images for Fake {
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure> {
        let beside = self.beside();
        self.call(Operation::Keep, |cloud, trouble| {
            cloud.keep(&beside, server, kind, label, trouble)
        })
        .await?
    }

    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure> {
        if region != REGION {
            return Err(wrong_region(region));
        }
        self.call(Operation::LookKept, |cloud, _| cloud.kept())
            .await
    }

    async fn delete_kept(&self, id: &str, _parts: &[String]) -> Result<(), Failure> {
        self.call(Operation::DeleteKept, |cloud, trouble| {
            cloud.delete_stored(id, trouble)
        })
        .await?
    }

    async fn kept_is_gone(
        &self,
        id: &str,
        _parts: &[String],
        _since: Timestamp,
    ) -> Result<bool, Failure> {
        self.call(Operation::KeptIsGone, |cloud, _| cloud.stored_is_gone(id))
            .await
    }

    async fn kept_price(&self, region: &str) -> Result<Usd, Failure> {
        self.price(region).await
    }
}

#[async_trait]
impl Registry for Fake {
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure> {
        if region != REGION {
            return Err(wrong_region(region));
        }
        self.call(Operation::Registry, |cloud, _| RegistryLogin {
            registry: format!("{}.registry.invalid", cloud.account_id),
            user: "fake".to_owned(),
            password: crate::REGISTRY_PASSWORD.to_owned(),
            until: Some(cloud.now + SignedDuration::from_hours(1)),
        })
        .await
    }

    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure> {
        if region != REGION {
            return Err(wrong_region(region));
        }
        self.call(Operation::Registry, |cloud, _| cloud.container_images())
            .await
    }
}
