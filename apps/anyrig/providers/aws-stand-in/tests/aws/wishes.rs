use anyrig_fake::REGION;
use anyrig_provider_contract::{FailureKind, Order, Provider, Wishes};
use anyrig_types::{money::Usd, server::Capacity};

use crate::rig::Rig;

const RUN: &str = "ec2:RunInstances";
const DISK: &str = "BlockDeviceMapping.1.Ebs.VolumeSize";
const BID: &str = "InstanceMarketOptions.SpotOptions.MaxPrice";

fn order(rig: &Rig, capacity: Capacity, wishes: Wishes) -> Order {
    Order {
        capacity,
        wishes,
        ..rig.order()
    }
}

fn cents(cents: u64) -> Option<Usd> {
    Some(Usd::from_micros(cents * 10_000))
}

/// The usual disk is in the price that was set aside. An hour with a disk of 100 GB costs $0.367 here.
#[tokio::test]
async fn a_larger_disk_starts_only_for_a_price_that_somebody_agreed_to() {
    let rig = Rig::new();
    let large = |most_per_hour| Wishes {
        disk_gib: Some(100),
        most_per_hour,
        ..Wishes::default()
    };
    for most in [None, cents(36)] {
        let order = order(&rig, Capacity::OnDemand, large(most));
        let refused = rig.aws.start(&order).await.expect_err("nobody agreed");
        assert!(!refused.may_have_happened(), "{refused:?}");
    }
    assert_eq!((rig.times(RUN), rig.fake.starts()), (0, 0));
    let order = order(&rig, Capacity::OnDemand, large(cents(37)));
    rig.aws.start(&order).await.expect("started");
    assert_eq!(rig.stand_in.last(RUN)[DISK], "100");
}

/// A bid is for the whole hour, so the disk and the address, $0.008 here, are not left for the server.
#[tokio::test]
async fn a_bid_is_the_most_that_the_whole_hour_costs() {
    let rig = Rig::new();
    let bid = |cents_an_hour| Wishes {
        bid: cents(cents_an_hour),
        ..Wishes::default()
    };
    let on_demand = order(&rig, Capacity::OnDemand, bid(30));
    let refused = rig.aws.start(&on_demand).await.expect_err("no bid there");
    assert_eq!(refused.kind, FailureKind::Unsupported);
    let nothing = order(&rig, Capacity::Spot, bid(0));
    rig.aws.start(&nothing).await.expect_err("nothing left");
    assert_eq!(rig.times(RUN), 0);
    for (cents, most) in [(30, "0.292000000000"), (900, "0.352000000000")] {
        let spot = order(&rig, Capacity::Spot, bid(cents));
        rig.aws.start(&spot).await.expect("started");
        assert_eq!(rig.stand_in.last(RUN)[BID], most);
    }
}

#[tokio::test]
async fn an_image_that_cannot_be_checked_starts_nothing() {
    let rig = Rig::new();
    for image in [
        "ami-0a1b2c3d4e5f60718".to_owned(),
        "elsewhere-1/ami-0a1b2c3d4e5f60718".to_owned(),
        format!("{REGION}/snap-0a1b2c3d4e5f60718"),
        // The stand-in does not say whose it is.
        format!("{REGION}/ami-0a1b2c3d4e5f60718"),
    ] {
        let wishes = Wishes {
            image: Some(image.clone()),
            ..Wishes::default()
        };
        let order = order(&rig, Capacity::OnDemand, wishes);
        let refused = rig.aws.start(&order).await.expect_err(&image);
        assert!(!refused.may_have_happened(), "{image}: {refused:?}");
    }
    assert_eq!((rig.times(RUN), rig.fake.starts()), (0, 0));
}

#[tokio::test]
async fn many_servers_take_one_question() {
    let rig = Rig::new();
    let (one, two) = (rig.start().await, rig.start().await);
    let before = rig.times("ec2:DescribeInstances");
    let ids = [one.id.clone(), two.id.clone()];
    let found = rig.aws.look_many(REGION, &ids).await.expect("an answer");
    assert_eq!(found.len(), 2);
    // The stand-in puts one on a page.
    assert_eq!(rig.times("ec2:DescribeInstances"), before + 2);
    let other = ["elsewhere-1/i-0a1b2c3d4e5f60718".to_owned()];
    assert!(rig.aws.look_many(REGION, &other).await.is_err());
}
