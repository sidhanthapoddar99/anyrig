use std::collections::BTreeSet;

use anyrig_aws::POLICY;
use anyrig_base::clock::Clock;
use anyrig_fake::REGION;
use anyrig_provider_contract::Provider;
use serde_json::Value;

use crate::rig::Rig;

/// One whole life asks for everything in the policy and for nothing else.
#[tokio::test]
async fn the_policy_has_every_right_that_is_used_and_no_other() {
    let rig = Rig::new();
    let since = rig.fake.now();
    rig.aws.account_id().await.expect("whose it is");
    rig.aws.offers(REGION).await.expect("offers");
    let order = rig.order();
    rig.aws.may_start(&order).await.expect("allowed");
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
