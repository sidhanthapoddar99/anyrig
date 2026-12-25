use anyrig_aws_stand_in::Fault;
use anyrig_fake::REGION;
use anyrig_provider_contract::{FailureKind, Provider};
use jiff::SignedDuration;

use crate::rig::Rig;

const LOOK: &str = "ec2:DescribeInstances";

#[tokio::test]
async fn a_tag_is_found_on_every_page_and_only_on_what_runs() {
    let rig = Rig::new();
    let order = rig.order();
    let machine = rig.aws.start(&order).await.expect("started");
    rig.start().await;
    // Each page has one server.
    for _ in 0..3 {
        rig.fake.copy_tag(&machine.id);
    }
    let found = rig.aws.find(&order.tag, REGION).await.expect("an answer");
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|one| one.tag.as_ref() == Some(&order.tag)));
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("ended");
    let found = rig.aws.find(&order.tag, REGION).await.expect("an answer");
    assert_eq!(
        found.len(),
        3,
        "the ended one is still shown, and does not count"
    );
    assert_eq!(
        rig.aws.find(&order.tag, "elsewhere-1").await,
        Ok(Vec::new())
    );
}

/// An answer that has more in it than was asked for would take a stranger's server for ours.
#[tokio::test]
async fn a_server_with_another_tag_is_not_found() {
    let rig = Rig::new();
    let (tag, other) = (rig.order().tag, rig.order().tag);
    for (mark, state, finds) in [
        (&tag, "running", 1),
        (&other, "running", 0),
        (&tag, "terminated", 0),
    ] {
        let answer = format!(
            "<DescribeInstancesResponse><reservationSet><item><instancesSet><item>\
             <instanceId>i-0123456789abcdef0</instanceId><instanceState><name>{state}</name></instanceState>\
             <launchTime>2026-01-01T00:00:00.000Z</launchTime><blockDeviceMapping/><tagSet><item>\
             <key>anyrig-server</key><value>{mark}</value></item></tagSet></item></instancesSet></item>\
             </reservationSet></DescribeInstancesResponse>"
        );
        rig.stand_in
            .fail(LOOK, Fault::Garbage(Box::leak(answer.into_boxed_str())));
        let found = rig.aws.find(&tag, REGION).await.expect("an answer");
        assert_eq!(found.len(), finds, "{mark} {state}");
    }
}

#[tokio::test]
async fn half_a_list_is_no_list() {
    let rig = Rig::new();
    let order = rig.order();
    let machine = rig.aws.start(&order).await.expect("started");
    rig.fake.copy_tag(&machine.id);
    for (answer, says) in [
        // The first page once more, for ever.
        (
            "<DescribeInstancesResponse><reservationSet/><nextToken>1</nextToken></DescribeInstancesResponse>",
            "the same page",
        ),
        (
            "<DescribeInstancesResponse><reservationSet/>",
            "cannot be read",
        ),
        ("<DescribeInstancesResponse/>", "no reservationSet"),
        (
            "<DescribeVolumesResponse><volumeSet/></DescribeVolumesResponse>",
            "begins with",
        ),
        (
            "<DescribeInstancesResponse><reservationSet><item><instancesSet><item><instanceId>i-1&amp;x\
             </instanceId></item></instancesSet></item></reservationSet></DescribeInstancesResponse>",
            "no ID of a server",
        ),
        (
            "<DescribeInstancesResponse><reservationSet><item><instancesSet><item>\
             <instanceId>i-0123456789abcdef0</instanceId><launchTime>soon</launchTime><blockDeviceMapping/>\
             <instanceState><name>running</name></instanceState></item></instancesSet></item>\
             </reservationSet></DescribeInstancesResponse>",
            "launchTime",
        ),
    ] {
        rig.stand_in.fail(LOOK, Fault::Garbage(answer));
        if says == "the same page" {
            rig.stand_in.fail(LOOK, Fault::Garbage(answer));
        }
        let failure = rig.aws.find(&order.tag, REGION).await.expect_err(says);
        assert_eq!(failure.kind, FailureKind::NoAnswer);
        assert!(failure.message.contains(says), "{says}: {failure:?}");
    }
    // The second page is lost, so the first one counts for nothing.
    rig.stand_in
        .fail(LOOK, Fault::Late(std::time::Duration::ZERO));
    rig.stand_in.fail(LOOK, Fault::Cut);
    rig.aws
        .find(&order.tag, REGION)
        .await
        .expect_err("half a list");
}

#[tokio::test]
async fn only_an_address_is_an_address() {
    let rig = Rig::new();
    let machine = rig.start().await;
    assert_eq!(
        rig.aws.address(&machine.id).await,
        Ok(None),
        "nobody answers here"
    );
    let answer = "<DescribeInstancesResponse><reservationSet><item><instancesSet><item>\
                  <instanceId>i-00000000000000001</instanceId><instanceState><name>running</name></instanceState>\
                  <launchTime>2026-01-01T00:00:00.000Z</launchTime><blockDeviceMapping/>\
                  <ipAddress>HERE</ipAddress></item></instancesSet></item></reservationSet>\
                  </DescribeInstancesResponse>";
    let with =
        |address: &str| Fault::Garbage(Box::leak(answer.replace("HERE", address).into_boxed_str()));
    assert!(
        machine.id.ends_with("i-00000000000000001"),
        "{}",
        machine.id
    );
    rig.stand_in.fail(LOOK, with("203.0.113.7"));
    let address = rig
        .aws
        .address(&machine.id)
        .await
        .expect("an answer")
        .expect("one");
    assert_eq!(
        (address.host.as_str(), address.port, address.user.as_str()),
        ("203.0.113.7", 22, "ubuntu")
    );
    rig.stand_in.fail(LOOK, with("a\n ProxyCommand x"));
    rig.aws.address(&machine.id).await.expect_err("no address");
}

#[tokio::test]
async fn an_id_from_elsewhere_reaches_no_request() {
    let rig = Rig::new();
    for id in [
        "",
        "server-1",
        "i-0123456789abcdef0",
        "nowhere-1/i-",
        "nowhere-1/vol-0123456789abcdef0",
        "nowhere-1/i-0123&x=1",
    ] {
        rig.aws.end(id, &[]).await.expect_err(id);
        rig.aws.look(id).await.expect_err(id);
    }
    assert_eq!(rig.stand_in.asked(), Vec::<String>::new());
    let machine = rig.start().await;
    let other = ["/dev/sda1".to_owned()];
    rig.aws
        .end(&machine.id, &other)
        .await
        .expect_err("no ID of a disk");
}

/// Between two calls of one program the time goes on, and the clock of AWS can be another one.
#[tokio::test]
async fn a_wrong_clock_here_is_named() {
    let rig = Rig::new();
    let machine = rig.start().await;
    let late = Clocked(rig.fake.clone());
    let mut settings = anyrig_aws_stand_in::settings(&rig.fake, &rig.home);
    settings.clock = Box::new(late);
    let failure = anyrig_aws::Aws::new(settings)
        .look(&machine.id)
        .await
        .expect_err("too old");
    assert_eq!(failure.kind, FailureKind::LoginExpired);
    assert!(failure.message.contains("clock is wrong"), "{failure:?}");
}

struct Clocked(anyrig_fake::Fake);

#[async_trait::async_trait]
impl anyrig_base::clock::Clock for Clocked {
    fn now(&self) -> jiff::Timestamp {
        self.0.now() - SignedDuration::from_mins(40)
    }

    async fn sleep(&self, time: SignedDuration) {
        self.0.sleep(time).await;
    }
}
