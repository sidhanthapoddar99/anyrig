//! One bucket, snapshot or image as the provider shows it. The provider has other calls for a bucket than for
//! the other two, and the rules above are the same for all three.

use anyrig_caps::ListPrice;
use anyrig_provider_contract::{Buckets, Failure, FailureKind, Images, KeptKind, Label, Provider};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    kept::What,
    money::Usd,
};
use jiff::Timestamp;

use crate::{Keeping, keeps_none};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) tag: Option<RecordId>,
    pub(crate) made_at: Option<Timestamp>,
    pub(crate) bytes: Option<u64>,
    pub(crate) is_ready: bool,
    /// The provider has given up making it.
    pub(crate) has_failed: bool,
    pub(crate) parts: Vec<String>,
}

/// What goes on billing although no server runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    Kept(What),
    /// A disk that no server holds.
    Disk,
    Address,
}

/// What the provider's own list asks for it in this region, and nothing when it does not say. This is the one place
/// where the price of something beside the servers comes in: every plan, cap, list and report goes by what it gives.
/// A price of 0 is not known either, because nobody keeps something for nothing.
pub async fn list_price(
    provider: &dyn Provider,
    what: Lasting,
    region: &str,
) -> Result<Option<ListPrice>, Failure> {
    let price = match what {
        Lasting::Kept(What::Bucket) => match provider.buckets() {
            Some(buckets) => Some(buckets.bucket_price(region).await?),
            None => None,
        },
        Lasting::Kept(What::Snapshot | What::Image) => match provider.images() {
            Some(images) => Some(images.kept_price(region).await?),
            None => None,
        },
        Lasting::Disk | Lasting::Address => match provider.market() {
            Some(market) => {
                let list = market.beside(region).await?;
                if what == Lasting::Disk {
                    list.disk_gib_month
                } else {
                    list.address_hour
                }
            }
            None => None,
        },
    };
    let price = price.filter(|price| *price > Usd::ZERO);
    Ok(price.map(|price| match what {
        Lasting::Address => ListPrice::Hour(price),
        Lasting::Kept(_) | Lasting::Disk => ListPrice::GibMonth(price),
    }))
}

/// What a GiB costs that leaves this region of the provider for the internet, and nothing when it does not say. Its
/// price falls with the sum of a month, which nobody here knows, so it is the highest one.
pub async fn traffic_price(provider: &dyn Provider, region: &str) -> Result<Option<Usd>, Failure> {
    let Some(market) = provider.market() else {
        return Ok(None);
    };
    let list = match market.beside(region).await {
        // A login that may not read the prices never can, and then a copy would never go.
        Err(why) if matches!(why.kind, FailureKind::Unsupported | FailureKind::NotAllowed) => {
            return Ok(None);
        }
        list => list?,
    };
    let steps = list.traffic_out.into_iter().map(|(_, each)| each);
    Ok(steps.max().filter(|each| *each > Usd::ZERO))
}

/// The two that come from a server's disk. A bucket is none of them.
fn kind(what: What) -> Option<KeptKind> {
    match what {
        What::Bucket => None,
        What::Snapshot => Some(KeptKind::Snapshot),
        What::Image => Some(KeptKind::Image),
    }
}

impl From<anyrig_provider_contract::Kept> for Shown {
    fn from(kept: anyrig_provider_contract::Kept) -> Self {
        Self {
            id: kept.id,
            tag: kept.tag,
            made_at: kept.made_at,
            bytes: kept.bytes,
            is_ready: kept.is_ready,
            has_failed: kept.has_failed,
            parts: kept.parts,
        }
    }
}

impl From<anyrig_provider_contract::Bucket> for Shown {
    fn from(bucket: anyrig_provider_contract::Bucket) -> Self {
        Self {
            id: bucket.id,
            tag: bucket.tag,
            made_at: bucket.made_at,
            bytes: None,
            // Whether it may be used is for `is_private` to say.
            is_ready: true,
            has_failed: false,
            parts: Vec::new(),
        }
    }
}

impl Keeping<'_> {
    pub(crate) fn buckets(&self) -> Result<&dyn Buckets, Refusal> {
        let buckets = self.provider.buckets();
        buckets.ok_or_else(|| keeps_none(self.provider.name(), What::Bucket))
    }

    pub(crate) fn images(&self, what: What) -> Result<&dyn Images, Refusal> {
        let images = self.provider.images();
        images.ok_or_else(|| keeps_none(self.provider.name(), what))
    }

    /// What a GiB costs in a month, as [`list_price`] has it. A provider that does not say it is refused, because no
    /// cap could count what is kept there.
    pub async fn price(&self, what: What, region: &str) -> Result<Usd, Refusal> {
        match what {
            What::Bucket => self.buckets().map(drop)?,
            What::Snapshot | What::Image => self.images(what).map(drop)?,
        }
        let listed = list_price(self.provider, Lasting::Kept(what), region).await?;
        if let Some(ListPrice::GibMonth(price)) = listed {
            return Ok(price);
        }
        Err(Refusal::new(
            Cause::CannotTell,
            format!(
                "{} does not say what a {} costs in {region}, so no cap could count it",
                self.provider.name(),
                what.word()
            ),
            "Try again later, or name another region",
        ))
    }

    /// Everything of this kind in this region. Only the provider's own answer counts, so none is an empty list.
    pub(crate) async fn shown(&self, what: What, region: &str) -> Result<Vec<Shown>, Refusal> {
        if let Some(kind) = kind(what) {
            let all = self.images(what)?.kept(region).await?;
            let its = all.into_iter().filter(|one| one.kind == kind);
            return Ok(its.map(Shown::from).collect());
        }
        let all = self.buckets()?.buckets().await?;
        let its = all.into_iter().filter(|one| one.region == region);
        Ok(its.map(Shown::from).collect())
    }

    /// The one with this ID, when the provider shows it.
    pub(crate) async fn look(
        &self,
        what: What,
        region: &str,
        id: &str,
    ) -> Result<Option<Shown>, Refusal> {
        let all = self.shown(what, region).await?;
        Ok(all.into_iter().find(|one| one.id == id))
    }

    /// Asks the provider for it. `server` is the provider's ID of the server whose disk is kept.
    pub(crate) async fn ask_for(
        &self,
        what: What,
        region: &str,
        server: Option<&str>,
        label: &Label,
    ) -> Result<Result<Shown, Failure>, Refusal> {
        let Some(kind) = kind(what) else {
            let made = self.buckets()?.make_bucket(region, label).await;
            return Ok(made.map(Shown::from));
        };
        let server = server.ok_or_else(|| Refusal::internal("No server was named to keep"))?;
        let made = self.images(what)?.keep(server, kind, label).await;
        Ok(made.map(Shown::from))
    }

    /// Asks the provider to delete exactly this one with these parts. A bucket has to be empty by then.
    pub(crate) async fn ask_to_delete(
        &self,
        what: What,
        id: &str,
        parts: &[String],
    ) -> Result<Result<(), Failure>, Refusal> {
        Ok(match what {
            What::Bucket => self.buckets()?.delete_bucket(id).await,
            _ => self.images(what)?.delete_kept(id, parts).await,
        })
    }

    /// True only when the provider says that it and its parts are gone. `since` is when it was asked for.
    pub(crate) async fn is_gone(
        &self,
        what: What,
        id: &str,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Refusal> {
        Ok(match what {
            What::Bucket => self.buckets()?.bucket_is_gone(id).await?,
            _ => self.images(what)?.kept_is_gone(id, parts, since).await?,
        })
    }
}
