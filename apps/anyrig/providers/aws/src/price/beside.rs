//! What else bills beside a server: disks, snapshots, buckets, addresses and traffic. None of it is part of what a
//! start sets aside. A price that is not clear in AWS's list is not known, and never nothing.

use std::path::Path;

use anyrig_base::files;
use anyrig_provider_contract::Beside;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{KEPT, usd};
use crate::{
    call::{Caller, known},
    price::list::{Product, single, steps},
    refused::Refused,
};

/// Raised with each change of the file, so that an older one is asked for again.
const VERSION: u32 = 1;

/// The prices of one region, as they are kept, in a trillionth of a dollar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct List {
    version: u32,
    region: String,
    at: Timestamp,
    snapshot: Option<u64>,
    bucket: Option<u64>,
    disk: Option<u64>,
    address: Option<u64>,
    traffic: Vec<(u64, u64)>,
}

impl List {
    fn beside(&self) -> Beside {
        Beside {
            snapshot_gib_month: self.snapshot.map(usd),
            // An image is a name for its snapshots, and AWS bills those.
            image_gib_month: self.snapshot.map(usd),
            bucket_gib_month: self.bucket.map(usd),
            disk_gib_month: self.disk.map(usd),
            address_hour: self.address.map(usd),
            traffic_out: self
                .traffic
                .iter()
                .map(|(from, price)| (*from, usd(*price)))
                .collect(),
        }
    }
}

impl Caller {
    /// From the file while it is fresh, and from AWS otherwise.
    pub(crate) async fn beside(&self, folder: &Path, region: &str) -> Result<Beside, Refused> {
        let region = known(region)?;
        let file = folder.join(format!("aws-{region}-beside.json"));
        let now = self.clock.now();
        let kept = files::read_private(&file).ok().flatten();
        let kept = kept.and_then(|text| serde_json::from_slice::<List>(&text).ok());
        if let Some(kept) = kept
            && kept.version == VERSION
            && kept.region == region
            && kept.at <= now
            && now < kept.at + KEPT
        {
            return Ok(kept.beside());
        }
        let list = self.ask_beside(region, now).await?;
        // A price that is missing may be a mistake of the moment, so only a full list is kept.
        let is_full = list.snapshot.is_some()
            && list.bucket.is_some()
            && list.disk.is_some()
            && list.address.is_some()
            && !list.traffic.is_empty();
        if is_full
            && files::private_folder(folder).is_ok()
            && let Ok(text) = serde_json::to_vec(&list)
        {
            let _ = files::write_private(&file, &text);
        }
        Ok(list.beside())
    }

    async fn ask_beside(&self, region: &str, now: Timestamp) -> Result<List, Refused> {
        let here = ("regionCode", region);
        let snapshots = [here, ("productFamily", "Storage Snapshot")];
        let disks = [here, ("volumeApiName", "gp3")];
        let addresses = [here, ("group", "VPCPublicIPv4Address")];
        let buckets = [here, ("productFamily", "Storage")];
        let traffic = [
            ("fromRegionCode", region),
            ("productFamily", "Data Transfer"),
            ("transferType", "AWS Outbound"),
        ];
        let (snapshots, disks, addresses, buckets, traffic) = tokio::try_join!(
            self.products("AmazonEC2", &snapshots),
            self.products("AmazonEC2", &disks),
            self.products("AmazonVPC", &addresses),
            self.products("AmazonS3", &buckets),
            self.traffic(&traffic),
        )?;
        // The first step of a bucket's price is the highest. It stands for all.
        let bucket = steps(named(&buckets, "TimedStorage-ByteHrs"), "GB-Mo");
        Ok(List {
            version: VERSION,
            region: region.to_owned(),
            at: now,
            snapshot: single(named(&snapshots, "EBS:SnapshotUsage"), "GB-Mo"),
            bucket: bucket.first().map(|(_, price)| *price),
            disk: single(named(&disks, "EBS:VolumeUsage.gp3"), "GB-Mo"),
            address: single(named(&addresses, "PublicIPv4:InUseAddress"), "Hrs"),
            traffic: steps(named(&traffic, "DataTransfer-Out-Bytes"), "GB"),
        })
    }

    /// Nobody could check by which names AWS's list takes a question for traffic. A list that refuses them says
    /// nothing about the price, and the other prices are good without it.
    async fn traffic(&self, filters: &[(&str, &str)]) -> Result<Vec<Product>, Refused> {
        match self.products("AWSDataTransfer", filters).await {
            Err(no) if no.code == "InvalidParameterException" => Ok(Vec::new()),
            answer => answer,
        }
    }
}

/// The products with exactly this usage, or with the short name of a region in front of it. Looking only at the end
/// would be wrong: `Global-DataTransfer-Out-Bytes` ends the same way and costs nothing.
fn named<'a>(products: &'a [Product], usage: &'a str) -> impl Iterator<Item = &'a Product> {
    products
        .iter()
        .filter(move |product| is_usage(&product.usage, usage))
}

pub(crate) fn is_usage(its: &str, usage: &str) -> bool {
    let Some(front) = its.strip_suffix(usage) else {
        return false;
    };
    let is_plain = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
    let short = front.strip_suffix('-');
    front.is_empty() || short.is_some_and(|short| !short.is_empty() && short.bytes().all(is_plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_short_name_of_a_region_may_stand_before_a_usage() {
        let usage = "DataTransfer-Out-Bytes";
        for (its, is) in [
            ("DataTransfer-Out-Bytes", true),
            ("MXC1-DataTransfer-Out-Bytes", true),
            ("Global-DataTransfer-Out-Bytes", false),
            ("-DataTransfer-Out-Bytes", false),
            ("USE1-EUC1-DataTransfer-Out-Bytes", false),
            ("DataTransfer-In-Bytes", false),
        ] {
            assert_eq!(is_usage(its, usage), is, "{its}");
        }
    }
}
