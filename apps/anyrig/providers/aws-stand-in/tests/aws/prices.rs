use std::fs;

use anyrig_aws_stand_in::Fault;
use anyrig_base::clock::Clock;
use anyrig_fake::{PRICE, REGION, TYPE};
use anyrig_provider_contract::{FailureKind, Provider};
use anyrig_types::{money::Usd, server::Capacity, specs::Specs};
use jiff::SignedDuration;

use crate::rig::Rig;

const LIST: &str = "pricing:GetProducts";

#[tokio::test]
async fn an_offer_costs_the_server_its_disk_and_its_address() {
    let rig = Rig::new();
    let offers = rig.aws.offers(REGION).await.expect("offers");
    let mut seen: Vec<_> = offers
        .iter()
        .map(|offer| {
            (
                offer.server_type.as_str(),
                offer.capacity == Capacity::Spot,
                offer.price_per_hour,
            )
        })
        .collect();
    seen.sort();
    // The type with two prices and the one for nothing are not there, and one of these is not sold as Spot.
    let with_disk_and_address = |server: u64| Usd::from_micros(server + 3_000 + 5_000);
    assert_eq!(
        seen,
        [
            ("g5.xlarge", false, with_disk_and_address(1_006_000)),
            (TYPE, false, PRICE),
            (TYPE, true, PRICE),
            ("t4g.small", false, with_disk_and_address(16_800)),
            ("x9.new", false, with_disk_and_address(1_000)),
        ]
    );
    assert!(rig.times(LIST) > 5, "the list has pages");
}

#[tokio::test]
async fn an_offer_says_what_the_type_has_and_when_aws_said_so() {
    let rig = Rig::new();
    let now = rig.fake.now();
    let offers = rig.aws.offers(REGION).await.expect("offers");
    let specs = |name: &str| {
        let offer = offers.iter().find(|offer| offer.server_type == name);
        offer.expect("it is sold").specs.text()
    };
    assert_eq!(specs(TYPE), "2 CPUs, 2 GiB, no GPU, x86_64");
    assert_eq!(specs("t4g.small"), "2 CPUs, 2 GiB, no GPU, arm64");
    assert_eq!(
        specs("g5.xlarge"),
        "4 CPUs, 16 GiB, 1 × A10G, 24 GiB, x86_64"
    );
    // It has a price, and AWS does not describe it.
    let unknown = offers.iter().find(|offer| offer.server_type == "x9.new");
    assert_eq!(unknown.expect("it is sold").specs, Specs::default());
    assert!(offers.iter().all(|offer| offer.as_of == now));
    rig.fake.pass_time(SignedDuration::from_hours(5));
    let kept = rig.again().offers(REGION).await.expect("offers");
    assert!(kept.iter().all(|offer| offer.as_of == now), "its age");
}

#[tokio::test]
async fn the_list_is_kept_for_a_day_and_no_longer() {
    let rig = Rig::new();
    let first = rig.aws.offers(REGION).await.expect("offers");
    let asked = rig.stand_in.asked().len();
    rig.fake.pass_time(SignedDuration::from_hours(23));
    assert_eq!(rig.again().offers(REGION).await, Ok(first.clone()));
    assert_eq!(rig.stand_in.asked().len(), asked, "nobody was asked");
    let anew = rig.again().offers_anew(REGION).await.expect("offers");
    assert!(rig.stand_in.asked().len() > asked, "somebody wants it anew");
    assert!(anew.iter().all(|offer| offer.as_of == rig.fake.now()));
    rig.fake.pass_time(SignedDuration::from_hours(23));
    rig.fake.raise_price();
    rig.fake.pass_time(SignedDuration::from_hours(2));
    let dearer = rig.again().offers(REGION).await.expect("offers");
    assert_ne!(dearer, first);
    // A file that something else wrote is no price list.
    let file = rig
        .home
        .with_file_name("prices")
        .join(format!("aws-{REGION}.json"));
    let whole = fs::read_to_string(&file).expect("kept");
    for broken in [
        "",
        "{}",
        &whole[..whole.len() / 2],
        &whole.replace("\"version\":2", "\"version\":1"),
    ] {
        let before = rig.times(LIST);
        fs::write(&file, broken).expect("written");
        assert_eq!(rig.again().offers(REGION).await, Ok(dearer.clone()));
        assert!(rig.times(LIST) > before, "{broken:?}");
    }
}

#[tokio::test]
async fn without_a_whole_list_there_is_no_price() {
    for fault in [
        Fault::Cut,
        Fault::Silent,
        Fault::Garbage("{}"),
        Fault::Garbage("{\"PriceList\":[\"{}\"]}"),
        Fault::Garbage("{\"PriceList\":[7]}"),
        Fault::Refuse(400, "AccessDeniedException"),
    ] {
        // Three questions leave at once, so a new cloud for each fault keeps late ones apart.
        let rig = Rig::new();
        rig.stand_in.fail(LIST, fault.clone());
        rig.aws.offers(REGION).await.expect_err("no price");
        assert!(!rig.home.with_file_name("prices").exists(), "{fault:?}");
    }
    let rig = Rig::new();
    assert_eq!(rig.aws.offers("elsewhere-1").await, Ok(Vec::new()));
    assert!(!rig.home.with_file_name("prices").exists());
    for region in [
        "",
        "../../x",
        "cn-north-1",
        "us-gov-west-1",
        "Nowhere-1",
        "a.example.com/",
    ] {
        let failure = rig.aws.offers(region).await.expect_err(region);
        assert_eq!(failure.kind, FailureKind::WrongRegion);
    }
}
