use std::collections::BTreeSet;

use anyrig_aws::POLICY;
use anyrig_aws_stand_in::Fault;
use anyrig_base::clock::Clock;
use anyrig_fake::REGION;
use anyrig_provider_contract::{FailureKind, Provider};
use serde_json::Value;

use crate::rig::Rig;

const RUN: &str = "ec2:RunInstances";

#[tokio::test]
async fn everything_that_a_login_lacks_is_named_at_once_and_nothing_starts() {
    let rig = Rig::new();
    rig.aws.may_start(&rig.order()).await.expect("allowed");
    assert_eq!(rig.stand_in.last(RUN)["DryRun"], "true");

    let no = || Fault::Refuse(403, "UnauthorizedOperation");
    rig.stand_in.fail(RUN, no());
    let missing = rig.aws.may_start(&rig.order()).await.expect_err("a right");
    let [one] = missing.as_slice() else {
        panic!("{missing:?}")
    };
    assert_eq!(one.kind, FailureKind::NotAllowed);
    let fix = one.fix.as_ref().expect("a fix");
    assert!(fix.contains(RUN), "{one:?}");

    let tries = rig.times(RUN);
    rig.stand_in.has_groups(&[]);
    rig.stand_in.fail("ec2:DescribeVolumes", no());
    let denied = Fault::Refuse(400, "AccessDeniedException");
    rig.stand_in.fail("pricing:GetProducts", denied);
    let missing = rig.aws.may_start(&rig.order()).await.expect_err("more");
    let said = format!("{missing:?}");
    for word in [
        "pricing:GetProducts",
        "ec2:DescribeVolumes",
        "security group",
    ] {
        assert!(said.contains(word), "{word}: {said}");
    }
    assert_eq!(missing.len(), 3);
    assert_eq!(rig.times(RUN), tries, "it is tried when nothing else lacks");

    rig.stand_in
        .fail(RUN, Fault::Garbage("<RunInstancesResponse/>"));
    rig.stand_in.has_groups(&[("sg-0a1b2c3d4e5f60718", true)]);
    let unclear = rig.aws.may_start(&rig.order()).await;
    assert_eq!(
        unclear.expect_err("no answer")[0].kind,
        FailureKind::NoAnswer
    );
    assert_eq!(rig.fake.starts(), 0);
}

/// One whole life asks for everything in the policy and for nothing else.
#[tokio::test]
async fn the_policy_has_every_right_that_is_used_and_no_other() {
    let rig = Rig::new();
    let since = rig.fake.now();
    rig.aws.account_id().await.expect("whose it is");
    rig.aws.offers(REGION).await.expect("offers");
    let order = rig.order();
    rig.aws.may_start(&order).await.expect("allowed");
    rig.aws.everything(REGION).await.expect("a list");
    let machine = rig.aws.start(&order).await.expect("started");
    rig.stand_in.leaves_disk(&machine.id);
    rig.aws.find(&order.tag, REGION).await.expect("found");
    rig.aws.look(&machine.id).await.expect("seen");
    rig.aws.address(&machine.id).await.expect("an answer");
    rig.aws
        .ends_when_off(&machine.id, &machine.parts)
        .await
        .expect("an answer");
    rig.aws.mark_proved(&machine.id).await.expect("marked");
    rig.aws
        .end(&machine.id, &machine.parts)
        .await
        .expect("ended");
    rig.aws
        .is_gone(&machine.id, &machine.parts, since)
        .await
        .expect("gone");

    let mut asked: BTreeSet<_> = rig.stand_in.asked().into_iter().collect();
    // These need no right, or the one that the sign-in itself gives.
    for free in ["sts:GetCallerIdentity", "sso:GetRoleCredentials"] {
        assert!(asked.remove(free), "{free}");
    }
    let policy: Value = serde_json::from_str(POLICY).expect("JSON");
    let mut given = BTreeSet::new();
    for statement in policy["Statement"].as_array().expect("statements") {
        assert_eq!(statement["Effect"], "Allow");
        match &statement["Action"] {
            Value::String(one) => _ = given.insert(one.clone()),
            many => given.extend(
                many.as_array()
                    .expect("actions")
                    .iter()
                    .map(|one| one.as_str().expect("one").to_owned()),
            ),
        }
    }
    assert_eq!(asked, given);
}
