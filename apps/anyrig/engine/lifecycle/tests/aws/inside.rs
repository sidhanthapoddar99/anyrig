//! What only a server can get wrong that has to end itself.

use anyrig_aws_stand_in::{Through, aws_with, files};
use anyrig_lifecycle::Outcome;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

#[tokio::test]
async fn a_server_whose_disk_would_stay_is_ended_at_once() {
    let rig = Rig::new();
    rig.fake.let_disks_stay();
    let refusal = rig.life().start(&request()).await.expect_err("no end");
    assert_eq!(refusal.cause, Cause::EndNotProved);
    assert!(refusal.message.contains("with its disk"), "{refusal:?}");
    rig.assert_settled();
}

/// The move stops at each of its calls and the connection goes with it. The next look says which end holds, and
/// the records hold the money for that one.
#[tokio::test]
async fn an_extend_that_is_cut_inside_the_server_leaves_one_end_that_is_paid_for() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let provider_id = rig.server(&id).provider_id.expect("an ID");
    let mut moved = 0;
    for calls in 0..20 {
        let old = rig.server(&id).proved_end.expect("proved");
        let new = old + SignedDuration::from_hours(1);
        rig.fake.cut_next_script(&provider_id, calls);
        let extended = rig.life().extend(&id, new).await;
        let real = rig.fake.end_of(&provider_id).expect("an end");
        let server = rig.server(&id);
        assert_eq!(server.proved_end, Some(real), "call {calls}");
        assert_eq!(real, if extended.is_ok() { new } else { old });
        assert!(server.reserved_end >= real, "call {calls}");
        moved += usize::from(extended.is_ok());
        assert_eq!(rig.recover().await, [Outcome::Fine], "call {calls}");
    }
    assert!((2..15).contains(&moved), "{moved} were moved");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

/// Nobody comes back after a program that died with two timers in the server. The earlier one ends it.
#[tokio::test]
async fn a_server_with_two_timers_ends_at_the_earlier_one() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let provider_id = rig.server(&id).provider_id.expect("an ID");
    let old = rig.server(&id).proved_end.expect("proved");
    // The script stops before it takes the first timer away.
    rig.fake.cut_next_script(&provider_id, 12);
    let access = rig.life();
    let later = rig.end_time(HOURS + 1);
    let access = anyrig_access::Access::new(access.home, &id, rig.limits);
    access.move_own_end(later).await.expect_err("cut off");
    assert_eq!(rig.fake.end_of(&provider_id), Some(old));
    access.own_end(&rig.fake).await.expect_err("two timers");
    rig.fake.pass_time(SignedDuration::from_hours(HOURS));
    assert_eq!(rig.fake.left(), []);
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    rig.assert_settled();
}

/// Another login cannot see the servers of this one, and AWS would say that it knows none of them.
#[tokio::test]
async fn recovery_leaves_the_servers_of_another_login_alone() {
    let mut rig = Rig::new();
    let id = rig.start(&request()).await;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS));
    let home = rig.home.root();
    let other = Through {
        fake: rig.fake.clone(),
        aws: aws_with(&rig.fake, home, files(home), "keys"),
    };
    let own = std::mem::replace(&mut rig.provider, Box::new(other));
    assert_eq!(rig.recover().await, []);
    assert!(rig.home.proof(&id).exists());
    rig.provider = own;
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    rig.assert_settled();
}
