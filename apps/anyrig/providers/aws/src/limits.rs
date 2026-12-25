//! How many calls AWS allows, and which of its buckets each request here is taken from.
//!
//! AWS counts for one account and one region, whoever calls. The numbers are those of its page on request
//! throttling. An account can have higher ones, and then anyrig is only more polite than it needs to be.

use anyrig_base::budget::Bucket;

use crate::call::Caller;

const RUN: Bucket = Bucket::each_second("RunInstances", 5, 2);
const TERMINATE: Bucket = Bucket::each_second("TerminateInstances", 100, 5);
const TAG: Bucket = Bucket::each_second("CreateTags and DeleteTags", 100, 10);
const DELETE: Bucket = Bucket::each_second("Disks, snapshots and images", 100, 5);
const COPY: Bucket = Bucket::each_second("CopyImage", 100, 1);
const CHANGE: Bucket = Bucket::each_second("Every other change", 50, 5);
const ONE: Bucket = Bucket::each_second("DescribeInstances with one ID", 500, 500);
const SEVERAL: Bucket = Bucket::each_second("DescribeInstances with several IDs", 250, 250);
const INSTANCES: Bucket = Bucket::each_second("DescribeInstances by pages or IDs", 100, 100);
const VOLUMES: Bucket = Bucket::each_second("DescribeVolumes by pages or IDs", 100, 100);
const IMAGES: Bucket = Bucket::each_second("DescribeImages by pages or IDs", 100, 100);
/// Such as a search for a tag, over everything of the account.
const SEARCH: Bucket = Bucket::each_second("Searches without IDs or pages", 50, 10);
const DESCRIBE: Bucket = Bucket::each_second("Every other question", 100, 20);
const REGISTRY: Bucket = Bucket::each_second("GetAuthorizationToken", 500, 500);

/// What AWS takes out of the bucket of 50 when neither an ID nor pages narrow it.
const SEARCHED: [&str; 5] = [
    "DescribeInstances",
    "DescribeVolumes",
    "DescribeSnapshots",
    "DescribeSecurityGroups",
    "DescribeSpotInstanceRequests",
];

/// The bucket of a request, by the right that it needs and its body. `None` where AWS publishes no number, as for
/// sign-ins and the price list. A guess there would let a price list with a hundred pages take minutes, so only a
/// refusal holds those back.
fn bucket(right: &str, body: &str) -> Option<&'static Bucket> {
    let (service, action) = right.split_once(':')?;
    if (service, action) == ("ecr", "GetAuthorizationToken") {
        return Some(&REGISTRY);
    }
    if service != "ec2" {
        return None;
    }
    let has = |word: &str| body.contains(word);
    let kind = match action {
        "RunInstances" => &RUN,
        "TerminateInstances" => &TERMINATE,
        "CreateTags" | "DeleteTags" => &TAG,
        "DeleteVolume" | "DeleteSnapshot" | "CreateSnapshot" | "DeregisterImage" => &DELETE,
        "CopyImage" => &COPY,
        "DescribeInstances" if has("&InstanceId.2=") => &SEVERAL,
        "DescribeInstances" if has("&InstanceId.1=") => &ONE,
        "DescribeInstances" if has("Name=instance-id&") || has("&MaxResults=") => &INSTANCES,
        "DescribeVolumes"
            if has("&VolumeId.1=") || has("Name=volume-id&") || has("&MaxResults=") =>
        {
            &VOLUMES
        }
        "DescribeImages" if has("&ImageId.1=") || has("Name=image-id&") || has("&MaxResults=") => {
            &IMAGES
        }
        _ if SEARCHED.contains(&action) => &SEARCH,
        _ if ["Describe", "Get", "List"]
            .iter()
            .any(|word| action.starts_with(word)) =>
        {
            &DESCRIBE
        }
        _ => &CHANGE,
    };
    Some(kind)
}

impl Caller {
    /// Waits for this request's turn, and counts it. An end waits for nothing.
    pub(crate) async fn spend(&self, region: &str, right: &str, body: &str) {
        if let (Some(calls), Some(bucket)) = (&self.calls, bucket(right, body)) {
            calls.spend(&*self.clock, region, bucket, 1).await;
        }
    }

    /// AWS refused it because there were too many.
    pub(crate) async fn too_many(&self, region: &str, right: &str, body: &str) {
        if let (Some(calls), Some(bucket)) = (&self.calls, bucket(right, body)) {
            calls.told_too_many(&*self.clock, region, bucket).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_taken_from_the_bucket_that_aws_takes_it_from() {
        let name = |right: &str, body: &str| bucket(right, body).map(|its| its.name);
        for (right, body, its) in [
            (
                "ec2:DescribeInstances",
                "Action=DescribeInstances&Version=2016-11-15&InstanceId.1=i-1",
                &ONE,
            ),
            (
                "ec2:DescribeInstances",
                "Action=DescribeInstances&InstanceId.1=i-1&InstanceId.2=i-2",
                &SEVERAL,
            ),
            (
                "ec2:DescribeInstances",
                "Action=DescribeInstances&Filter.1.Name=instance-id&Filter.1.Value.1=i-1",
                &INSTANCES,
            ),
            (
                "ec2:DescribeInstances",
                "Action=DescribeInstances&Filter.1.Name=tag%3Aanyrig-server&Filter.1.Value.1=rec",
                &SEARCH,
            ),
            (
                "ec2:DescribeVolumes",
                "Action=DescribeVolumes&Filter.1.Name=volume-id&Filter.1.Value.1=vol-1",
                &VOLUMES,
            ),
            (
                "ec2:DescribeSpotPriceHistory",
                "Action=DescribeSpotPriceHistory",
                &DESCRIBE,
            ),
            ("ec2:RunInstances", "Action=RunInstances", &RUN),
            ("ec2:CreateImage", "Action=CreateImage", &CHANGE),
        ] {
            assert_eq!(name(right, body), Some(its.name), "{right} {body}");
        }
        assert_eq!(name("pricing:GetProducts", "{}"), None);
        assert_eq!(name("sts:GetCallerIdentity", ""), None);
    }
}
