use std::collections::HashMap;

use anyrig_aws_stand_in::Fault;
use anyrig_fake::REGION;
use anyrig_provider_contract::{FailureKind, KeptKind, Order, Provider, Thing};
use anyrig_types::server::Capacity;
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::Unit;

use crate::rig::Rig;

const RUN: &str = "ec2:RunInstances";

/// The tags of one part of the request.
fn tags(asked: &HashMap<String, String>, number: u32) -> (String, HashMap<String, String>) {
    let part = format!("TagSpecification.{number}");
    let tags = (1..=5).map(|tag| {
        let field = |name: &str| asked[&format!("{part}.Tag.{tag}.{name}")].clone();
        (field("Key"), field("Value"))
    });
    (
        asked[&format!("{part}.ResourceType")].clone(),
        tags.collect(),
    )
}

#[tokio::test]
async fn one_request_asks_for_the_whole_server() {
    let rig = Rig::new();
    let order = rig.order();
    let machine = rig.aws.start(&order).await.expect("started");
    assert_eq!(rig.times(RUN), 1);
    let asked = rig.stand_in.last(RUN);
    for (field, value) in [
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("InstanceType", "t3.small"),
        ("ClientToken", order.tag.as_str()),
        ("ImageId", "ami-0a1b2c3d4e5f60718"),
        ("SecurityGroupId.1", "sg-0a1b2c3d4e5f60718"),
        ("InstanceInitiatedShutdownBehavior", "terminate"),
        ("BlockDeviceMapping.1.DeviceName", "/dev/sda1"),
        ("BlockDeviceMapping.1.Ebs.DeleteOnTermination", "true"),
        ("BlockDeviceMapping.1.Ebs.VolumeType", "gp3"),
        ("BlockDeviceMapping.1.Ebs.VolumeSize", "30"),
        ("MetadataOptions.HttpTokens", "required"),
        ("MetadataOptions.HttpPutResponseHopLimit", "1"),
        ("CreditSpecification.CpuCredits", "standard"),
        ("UserData", &BASE64_STANDARD.encode(&order.boot)),
    ] {
        assert_eq!(asked.get(field).map(String::as_str), Some(value), "{field}");
    }
    let is_other = |name: &&String| {
        name.starts_with("IamInstanceProfile") || name.starts_with("InstanceMarket")
    };
    assert_eq!(asked.keys().find(is_other), None);
    for (number, thing) in [(1, "instance"), (2, "volume")] {
        let (kind, tags) = tags(&asked, number);
        assert_eq!(kind, thing);
        assert_eq!(tags["anyrig-server"], order.tag.as_str());
        assert_eq!(tags["anyrig-state"], "pending");
        assert_eq!(tags["Name"], "trial & error");
        assert_eq!(tags["anyrig-project"], "loom _bench_");
        let end = order.end.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        assert_eq!(tags["anyrig-planned-end"], end);
    }
    assert!(machine.pending);
    assert_eq!(machine.tag, Some(order.tag));
    assert_eq!(
        machine.parts,
        rig.fake.disks(),
        "its disk came with a later answer"
    );
    assert!(
        machine.id.starts_with(&format!("{REGION}/i-")),
        "{}",
        machine.id
    );
    rig.aws.mark_proved(&machine.id).await.expect("marked");
    let now = rig
        .aws
        .look(&machine.id)
        .await
        .expect("an answer")
        .expect("it runs");
    assert!(!now.pending);
}

#[tokio::test]
async fn spot_never_costs_more_than_what_was_set_aside() {
    let rig = Rig::new();
    let order = Order {
        capacity: Capacity::Spot,
        ..rig.order()
    };
    rig.aws.start(&order).await.expect("started");
    let asked = rig.stand_in.last(RUN);
    for (field, value) in [
        ("MarketType", "spot"),
        ("SpotOptions.SpotInstanceType", "one-time"),
        ("SpotOptions.InstanceInterruptionBehavior", "terminate"),
        ("SpotOptions.MaxPrice", "0.352000000000"),
    ] {
        let field = format!("InstanceMarketOptions.{field}");
        assert_eq!(
            asked.get(&field).map(String::as_str),
            Some(value),
            "{field}"
        );
    }
    let unknown = Order {
        capacity: Capacity::Spot,
        server_type: "mac2.metal".to_owned(),
        ..rig.order()
    };
    assert!(rig.aws.start(&unknown).await.is_err());
    assert_eq!(rig.fake.starts(), 1);
}

#[tokio::test]
async fn what_the_account_lacks_is_named_before_anything_starts() {
    let rig = Rig::new();
    for (groups, says, fix) in [
        (
            &[][..],
            "no security group",
            "aws ec2 create-security-group --region nowhere-1 --profile test",
        ),
        (
            &[("sg-00000001", false)],
            "lets no ssh in",
            "--group-id sg-00000001 --protocol tcp --port 22",
        ),
        (
            &[("sg-00000001", true), ("sg-00000002", true)],
            "2 security groups",
            "aws ec2 delete-tags",
        ),
    ] {
        rig.stand_in.has_groups(groups);
        let failure = rig.aws.start(&rig.order()).await.expect_err(says);
        assert_eq!(failure.kind, FailureKind::NotSetUp);
        assert!(failure.message.contains(says), "{failure:?}");
        assert!(
            failure.fix.as_ref().is_some_and(|own| own.contains(fix)),
            "{failure:?}"
        );
    }
    rig.stand_in.has_no_network();
    let failure = rig.aws.start(&rig.order()).await.expect_err("no network");
    assert_eq!(failure.kind, FailureKind::NotSetUp);
    assert!(
        failure
            .fix
            .expect("a fix")
            .contains("aws ec2 create-default-vpc")
    );
    let unknown = Order {
        server_type: "t9.none".to_owned(),
        ..rig.order()
    };
    let failure = rig.aws.start(&unknown).await.expect_err("no such type");
    assert_eq!(failure.kind, FailureKind::WrongRegion);
    assert_eq!((rig.times(RUN), rig.fake.starts()), (0, 0));
}

/// What AWS documents as refused started nothing. Everything else may have.
#[tokio::test]
async fn a_refused_start_started_nothing_and_an_unclear_one_may_have() {
    let rig = Rig::new();
    for (status, code, kind) in [
        (500, "InsufficientInstanceCapacity", FailureKind::NoCapacity),
        (400, "VcpuLimitExceeded", FailureKind::QuotaFull),
        (400, "InstanceLimitExceeded", FailureKind::QuotaFull),
        (403, "UnauthorizedOperation", FailureKind::NotAllowed),
        (400, "PendingVerification", FailureKind::NotSetUp),
        (400, "Unsupported", FailureKind::WrongRegion),
        (400, "InvalidParameterCombination", FailureKind::Unsupported),
        (500, "InternalError", FailureKind::NoAnswer),
        (503, "Unavailable", FailureKind::NoAnswer),
        (400, "IdempotentParameterMismatch", FailureKind::NoAnswer),
    ] {
        let before = rig.times(RUN);
        rig.stand_in.fail(RUN, Fault::Refuse(status, code));
        let failure = rig.aws.start(&rig.order()).await.expect_err(code);
        assert_eq!(failure.kind, kind, "{code}: {failure:?}");
        assert_eq!(
            rig.times(RUN),
            before + 1,
            "{code}: a start is not asked for twice"
        );
    }
    assert_eq!(rig.fake.starts(), 0);
}

#[tokio::test]
async fn a_start_whose_answer_is_lost_is_found_and_never_doubled() {
    for fault in [
        Fault::Silent,
        Fault::Cut,
        Fault::Garbage("<html>hello</html>"),
        Fault::Garbage("{}"),
        Fault::Garbage("<RunInstancesResponse><instancesSet/></RunInstancesResponse>"),
    ] {
        let rig = Rig::new();
        let order = rig.order();
        rig.stand_in.fail(RUN, fault.clone());
        let failure = rig.aws.start(&order).await.expect_err("lost");
        assert!(failure.may_have_happened(), "{fault:?}: {failure:?}");
        assert_eq!(rig.times(RUN), 1, "{fault:?}");
        let found = rig.aws.find(&order.tag, REGION).await.expect("an answer");
        assert_eq!(found.len(), 1, "{fault:?}");
        // The same start once more is the same server.
        let again = rig.aws.start(&order).await.expect("the first one");
        assert_eq!((again, rig.fake.starts()), (found[0].clone(), 1));
    }
}

#[tokio::test]
async fn a_question_before_the_start_that_goes_wrong_starts_nothing() {
    for action in [
        "ec2:DescribeInstanceTypes",
        "ec2:DescribeImages",
        "ec2:DescribeVpcs",
        "ec2:DescribeSecurityGroups",
        "ssm:GetParameter",
    ] {
        for fault in [Fault::Silent, Fault::Cut, Fault::Garbage("<a/>")] {
            let rig = Rig::new();
            rig.stand_in.fail(action, fault.clone());
            let failure = rig.aws.start(&rig.order()).await.expect_err(action);
            assert!(
                !failure.may_have_happened(),
                "{action} {fault:?}: {failure:?}"
            );
            assert_eq!(rig.times(RUN), 0, "{action} {fault:?}");
        }
    }
}

/// It lists what runs and the disks that nobody holds, whoever made them.
#[tokio::test]
async fn everything_that_can_cost_money_is_listed_and_nothing_changes() {
    let rig = Rig::new();
    let order = rig.order();
    let ours = rig.aws.start(&order).await.expect("started");
    let theirs = rig.fake.start_by_hand("their database");
    let ended = rig.start().await;
    rig.stand_in.leaves_disk(&ended.id);
    rig.aws.end(&ended.id, &[]).await.expect("ended");
    let before = (rig.fake.held().len(), rig.fake.disks());

    let seen = rig.aws.everything(REGION).await.expect("a list");
    let of = |id: &str| seen.iter().find(|one| one.id == id).expect(id);
    let one = of(&ours.id);
    assert_eq!(one.thing, Thing::Server);
    assert_eq!((one.tag.as_ref(), one.pending), (Some(&order.tag), true));
    assert_eq!(one.project.as_deref(), Some("loom _bench_"));
    assert_eq!(
        one.planned_end,
        Some(order.end.round(Unit::Second).expect("a time"))
    );
    assert_eq!(one.server_type.as_deref(), Some("t3.small"));
    let other = of(&theirs);
    assert_eq!((&other.tag, &other.planned_end), (&None, &None));
    assert_eq!(other.name.as_deref(), Some("their database"));
    assert_eq!(other.server_type.as_deref(), Some("db.large"));
    let disk = of(&ended.parts[0]);
    assert_eq!(
        (disk.thing, disk.state.as_str()),
        (Thing::Disk, "available")
    );
    assert!(disk.tag.is_some());
    assert_eq!(
        seen.len(),
        3,
        "a disk that a server holds is not listed: {seen:?}"
    );
    assert_eq!((rig.fake.held().len(), rig.fake.disks()), before);
    assert_eq!(rig.aws.everything("elsewhere-1").await, Ok(Vec::new()));
}

/// What is kept costs money without a server. A login that may not ask for it gets a line that says so, and never a
/// list that looks whole.
#[tokio::test]
async fn what_is_kept_is_listed_too_and_a_missing_right_is_named() {
    let rig = Rig::new();
    rig.fake.switch_account("123456789012");
    let machine = rig.start().await;
    let label = rig.label();
    let images = rig.aws.images().expect("AWS has images");
    let kept = images.keep(&machine.id, KeptKind::Image, &label).await;
    let kept = kept.expect("kept");
    let buckets = Provider::buckets(&rig.aws).expect("AWS has buckets");
    let made = buckets.make_bucket(REGION, &label).await.expect("made");
    let seen = rig.aws.everything(REGION).await.expect("a list");
    for (thing, id) in [(Thing::Image, &kept.id), (Thing::Bucket, &made.id)] {
        let one = seen.iter().find(|one| one.id == *id).expect("listed");
        assert_eq!((one.thing, one.tag.as_ref()), (thing, Some(&label.tag)));
    }

    let no = || Fault::Refuse(403, "UnauthorizedOperation");
    rig.stand_in.fail("ec2:DescribeImages", no());
    rig.stand_in.fail("s3:ListAllMyBuckets", no());
    let seen = rig.aws.everything(REGION).await.expect("the servers");
    let of = |thing| seen.iter().filter(move |one| one.thing == thing);
    assert_eq!(of(Thing::Server).count(), 1);
    for thing in [Thing::Snapshot, Thing::Bucket] {
        let lines: Vec<_> = of(thing).collect();
        assert_eq!(lines.len(), 1, "{seen:?}");
        assert!(lines[0].state.contains("not known"), "{:?}", lines[0]);
    }
}
