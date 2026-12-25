use anyrig_aws_stand_in::{Fault, PROFILE};
use anyrig_base::{budget, clock::Clock, home::Home, pace::Pace};
use anyrig_fake::{Operation, Trouble};
use anyrig_provider_contract::{FailureKind, Provider};
use jiff::SignedDuration;

use crate::rig::Rig;

const END: &str = "ec2:TerminateInstances";

#[tokio::test]
async fn a_server_is_gone_only_when_aws_says_so() {
    let rig = Rig::new();
    let since = rig.fake.now();
    let machine = rig.start().await;
    let is_gone = async || rig.aws.is_gone(&machine.id, &machine.parts, since).await;
    assert_eq!(is_gone().await, Ok(false));
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("ended");
    assert_eq!(is_gone().await, Ok(true), "AWS shows it as ended");
    assert_eq!(rig.aws.look(&machine.id).await, Ok(None));
    for (action, faults) in [("ec2:DescribeInstances", 4), ("ec2:DescribeVolumes", 4)] {
        for fault in [
            Fault::Silent,
            Fault::Cut,
            Fault::Garbage("<x/>"),
            Fault::Refuse(403, "UnauthorizedOperation"),
        ] {
            rig.stand_in.fail(action, fault.clone());
            is_gone().await.expect_err("no answer is no end");
        }
        assert!(rig.times(action) >= faults);
    }
    // Later AWS does not show it any more.
    rig.fake.pass_time(SignedDuration::from_hours(2));
    assert_eq!(is_gone().await, Ok(true));
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("ending it again");
}

/// AWS says for a while that it knows no such server, although it was just started.
#[tokio::test]
async fn an_unknown_server_is_gone_only_long_after_its_start() {
    let rig = Rig::new();
    let since = rig.fake.now();
    let id = "nowhere-1/i-0123456789abcdef0";
    for (minutes, is_gone) in [(0, false), (59, false), (2, true)] {
        rig.fake.pass_time(SignedDuration::from_mins(minutes));
        assert_eq!(
            rig.aws.is_gone(id, &[], since).await,
            Ok(is_gone),
            "{minutes}"
        );
    }
}

#[tokio::test]
async fn an_answer_about_another_server_says_nothing() {
    let rig = Rig::new();
    let since = rig.fake.now();
    let machine = rig.start().await;
    rig.stand_in.fail(
        "ec2:DescribeInstances",
        Fault::Garbage(
            "<DescribeInstancesResponse><reservationSet><item><instancesSet><item>\
             <instanceId>i-0fffffffffffffff0</instanceId><instanceState><name>terminated</name></instanceState>\
             <launchTime>2026-01-01T00:00:00.000Z</launchTime><blockDeviceMapping/></item></instancesSet></item>\
             </reservationSet></DescribeInstancesResponse>",
        ),
    );
    let failure = rig
        .aws
        .is_gone(&machine.id, &[], since)
        .await
        .expect_err("another one");
    assert!(failure.message.contains("another server"), "{failure:?}");
    rig.stand_in.fail(
        END,
        Fault::Garbage("<TerminateInstancesResponse><instancesSet/></TerminateInstancesResponse>"),
    );
    let failure = rig
        .aws
        .end(&machine.id, &[])
        .await
        .expect_err("it names none");
    assert!(failure.may_have_happened());
}

#[tokio::test]
async fn a_server_that_would_stay_when_it_is_off_has_no_end() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let ends = async |parts: &[String]| rig.aws.ends_when_off(&machine.id, parts).await;
    assert_eq!(ends(&machine.parts).await, Ok(true));
    assert_eq!(ends(&[]).await, Ok(false), "nobody knows its disk");
    assert_eq!(ends(&["vol-0000000000000ffff".to_owned()]).await, Ok(false));
    for answer in [Fault::Garbage("<x/>"), Fault::Cut] {
        rig.stand_in.fail("ec2:DescribeInstanceAttribute", answer);
        ends(&machine.parts).await.expect_err("unreadable");
    }
    rig.stand_in.leaves_disk(&machine.id);
    assert_eq!(ends(&machine.parts).await, Ok(false));
    let other = rig.start().await;
    rig.stand_in.only_stops(&other.id);
    assert_eq!(
        rig.aws.ends_when_off(&other.id, &other.parts).await,
        Ok(false)
    );
}

#[tokio::test]
async fn a_disk_that_stays_is_deleted_or_named() {
    let rig = Rig::new();
    let since = rig.fake.now();
    let machine = rig.start().await;
    rig.stand_in.leaves_disk(&machine.id);
    // Somebody's own disk hangs on the same server.
    let extra = rig.fake.add_disk(&machine.id);
    rig.stand_in.fail(
        "ec2:DeleteVolume",
        Fault::Refuse(403, "UnauthorizedOperation"),
    );
    let failure = rig
        .aws
        .end(&machine.id, &machine.parts)
        .await
        .expect_err("it stays");
    assert_eq!(failure.kind, FailureKind::NotAllowed);
    assert!(failure.message.contains(&machine.parts[0]), "{failure:?}");
    let fix = failure.fix.expect("a fix");
    assert!(
        fix.contains(&format!(
            "aws ec2 delete-volume --volume-id {}",
            machine.parts[0]
        )),
        "{fix}"
    );
    assert_eq!(
        rig.aws.is_gone(&machine.id, &machine.parts, since).await,
        Ok(false)
    );
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("deleted");
    assert_eq!(
        rig.aws.is_gone(&machine.id, &machine.parts, since).await,
        Ok(true)
    );
    assert_eq!(rig.fake.disks(), [extra]);
}

#[tokio::test]
async fn too_many_requests_are_waited_out_with_a_limit() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let busy = || Fault::Refuse(503, "RequestLimitExceeded");
    for action in [END, "ec2:DescribeInstances"] {
        rig.stand_in.fail(action, busy());
        rig.stand_in.fail(action, busy());
    }
    assert!(
        rig.aws
            .look(&machine.id)
            .await
            .expect("the third answer")
            .is_some()
    );
    let before = rig.times(END);
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("ended");
    assert_eq!(rig.times(END), before + 3);
    // Only a person asks for a second start, so it is not made again, although AWS did not even look at it.
    let starts = rig.times("ec2:RunInstances");
    rig.stand_in.fail("ec2:RunInstances", busy());
    let refused = rig.aws.start(&rig.order()).await.expect_err("too many");
    assert_eq!(refused.kind, FailureKind::RateLimited);
    assert_eq!(rig.times("ec2:RunInstances"), starts + 1);

    // Each request that really goes out is counted, the ones that were refused too, and everybody hears of those.
    let used = budget::used(&rig.home, &rig.fake);
    let of = |name: &str| used.iter().find(|its| its.bucket == name).expect("counted");
    assert_eq!(
        of("TerminateInstances").last_minute as usize,
        rig.times(END)
    );
    assert!(of("TerminateInstances").refused_at.is_some());
    let runs = rig.times("ec2:RunInstances");
    assert_eq!(of("RunInstances").last_minute as usize, runs);
    let home = Home::at(&rig.home).expect("a home");
    assert!(!Pace::of(&home, "aws", PROFILE).rest().is_zero());
    for _ in 0..200 {
        rig.stand_in.fail("ec2:DescribeInstances", busy());
    }
    let began = std::time::Instant::now();
    let failure = rig.aws.look(&machine.id).await.expect_err("for ever");
    assert!(began.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(failure.kind, FailureKind::RateLimited);
    assert!(rig.times("ec2:DescribeInstances") < 30);
}

/// Questions that hang do not keep a server running.
#[tokio::test]
async fn an_end_never_waits_behind_a_question() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let slow = std::time::Duration::from_secs(3);
    for _ in 0..20 {
        rig.stand_in
            .fail("ec2:DescribeInstances", Fault::Late(slow));
    }
    let began = std::time::Instant::now();
    let looks = async {
        for look in (0..20).map(|_| rig.aws.look(&machine.id)) {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(5), look).await;
        }
    };
    let end = rig.aws.end(&machine.id, &machine.parts);
    let ((), ended) = tokio::join!(looks, end);
    ended.expect("ended");
    assert!(began.elapsed() < slow, "{:?}", began.elapsed());
    assert_eq!(rig.fake.left(), []);
}

/// A server that AWS goes on ending is not gone, and it is asked again.
#[tokio::test]
async fn an_end_that_hangs_is_not_over() {
    let rig = Rig::new();
    let since = rig.fake.now();
    let machine = rig.start().await;
    rig.fake.make_trouble(Operation::End, Trouble::Hangs);
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("accepted");
    assert_eq!(
        rig.aws.is_gone(&machine.id, &machine.parts, since).await,
        Ok(false)
    );
    // Also when nobody knows of a disk that would still show it.
    assert_eq!(rig.aws.is_gone(&machine.id, &[], since).await, Ok(false));
    rig.fake.finish_deletions();
    assert_eq!(
        rig.aws.is_gone(&machine.id, &machine.parts, since).await,
        Ok(true)
    );
}
