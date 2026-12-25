//! What is kept without a server. It bills by the month, so nothing about it is as urgent as the end of a server:
//! all of it leaves room for ends, as a start does, also where something is deleted.

use std::time::Duration;

use anyrig_base::{
    budget::{self, Purpose},
    random,
};
use anyrig_provider_contract::{
    AgeRule, Bucket, Buckets, ContainerImage, Content, Failure, FailureKind, Images, Kept,
    KeptKind, Label, Link, Object, Page, Registry, RegistryLogin, Way,
};
use anyrig_types::money::Usd;
use async_trait::async_trait;
use jiff::Timestamp;
use tokio::time::sleep;

use super::{PAUSE, Polite, again};

impl Polite {
    fn its_buckets(&self) -> Result<&dyn Buckets, Failure> {
        let buckets = self.inner.buckets();
        buckets.ok_or_else(|| self.inner.cannot("keep files in a bucket"))
    }

    fn its_images(&self) -> Result<&dyn Images, Failure> {
        let images = self.inner.images();
        images.ok_or_else(|| self.inner.cannot("keep a disk"))
    }

    fn its_registry(&self) -> Result<&dyn Registry, Failure> {
        let registry = self.inner.registry();
        registry.ok_or_else(|| self.inner.cannot("keep container images"))
    }

    /// Makes something that bills. It goes out once, like a start: an adapter may need several requests for it, and
    /// when the last one is refused the first ones have made something already.
    async fn once<T>(&self, call: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
        let _ = self.looks_around().await;
        let made = budget::with(Purpose::Change, call).await;
        if let Err(failure) = &made
            && failure.kind == FailureKind::RateLimited
        {
            self.manners.slow_down();
        }
        made
    }
}

/// One call that may be made again.
macro_rules! ask {
    ($self:ident, $its:ident, $method:ident ( $($argument:expr),* )) => {{
        let its = $self.$its()?;
        again!($self, its, Change, $method($($argument),*))
    }};
}

#[async_trait]
impl Buckets for Polite {
    async fn buckets(&self) -> Result<Vec<Bucket>, Failure> {
        ask!(self, its_buckets, buckets())
    }

    async fn make_bucket(&self, region: &str, label: &Label) -> Result<Bucket, Failure> {
        self.once(self.its_buckets()?.make_bucket(region, label))
            .await
    }

    async fn objects(
        &self,
        bucket: &str,
        prefix: &str,
        page: Option<&str>,
    ) -> Result<Page<Object>, Failure> {
        ask!(self, its_buckets, objects(bucket, prefix, page))
    }

    async fn link(
        &self,
        bucket: &str,
        key: &str,
        way: Way,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        ask!(self, its_buckets, link(bucket, key, way, until))
    }

    async fn held_link(
        &self,
        bucket: &str,
        key: &str,
        piece: Option<(&str, u32)>,
        content: &Content,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        ask!(
            self,
            its_buckets,
            held_link(bucket, key, piece, content, until)
        )
    }

    async fn delete_object(&self, bucket: &str, key: &str) -> Result<(), Failure> {
        ask!(self, its_buckets, delete_object(bucket, key))
    }

    async fn delete_bucket(&self, bucket: &str) -> Result<(), Failure> {
        ask!(self, its_buckets, delete_bucket(bucket))
    }

    async fn bucket_is_gone(&self, bucket: &str) -> Result<bool, Failure> {
        ask!(self, its_buckets, bucket_is_gone(bucket))
    }

    async fn bucket_price(&self, region: &str) -> Result<Usd, Failure> {
        ask!(self, its_buckets, bucket_price(region))
    }

    async fn is_private(&self, bucket: &str) -> Result<bool, Failure> {
        ask!(self, its_buckets, is_private(bucket))
    }

    async fn delete_after(
        &self,
        bucket: &str,
        prefix: &str,
        days: u32,
    ) -> Result<AgeRule, Failure> {
        ask!(self, its_buckets, delete_after(bucket, prefix, days))
    }

    async fn begin_pieces(&self, bucket: &str, key: &str) -> Result<String, Failure> {
        self.once(self.its_buckets()?.begin_pieces(bucket, key))
            .await
    }

    async fn piece(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        number: u32,
        until: Timestamp,
    ) -> Result<Link, Failure> {
        ask!(self, its_buckets, piece(bucket, key, copy, number, until))
    }

    async fn finish_pieces(
        &self,
        bucket: &str,
        key: &str,
        copy: &str,
        marks: &[String],
    ) -> Result<(), Failure> {
        ask!(self, its_buckets, finish_pieces(bucket, key, copy, marks))
    }

    async fn drop_pieces(&self, bucket: &str, key: &str, copy: &str) -> Result<(), Failure> {
        ask!(self, its_buckets, drop_pieces(bucket, key, copy))
    }
}

#[async_trait]
impl Images for Polite {
    async fn keep(&self, server: &str, kind: KeptKind, label: &Label) -> Result<Kept, Failure> {
        self.once(self.its_images()?.keep(server, kind, label))
            .await
    }

    async fn kept(&self, region: &str) -> Result<Vec<Kept>, Failure> {
        ask!(self, its_images, kept(region))
    }

    async fn delete_kept(&self, id: &str, parts: &[String]) -> Result<(), Failure> {
        ask!(self, its_images, delete_kept(id, parts))
    }

    async fn kept_is_gone(
        &self,
        id: &str,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Failure> {
        ask!(self, its_images, kept_is_gone(id, parts, since))
    }

    async fn kept_price(&self, region: &str) -> Result<Usd, Failure> {
        ask!(self, its_images, kept_price(region))
    }
}

#[async_trait]
impl Registry for Polite {
    async fn registry_login(&self, region: &str) -> Result<RegistryLogin, Failure> {
        ask!(self, its_registry, registry_login(region))
    }

    async fn container_images(&self, region: &str) -> Result<Vec<ContainerImage>, Failure> {
        ask!(self, its_registry, container_images(region))
    }
}
