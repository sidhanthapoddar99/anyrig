//! An end is proved by the Console, and gone is only what the network says is closed.

use anyrig_provider_contract::{FailureKind, Provider};
use jiff::{SignedDuration, Timestamp};

use super::{
    Bench,
    console::{Break, DSEQ, OWNER},
};

async fn started() -> (Bench, String) {
    let bench = Bench::new();
    let order = bench.order("cpu.2", SignedDuration::from_hours(3));
    let made = bench.akash.start(&order).await.expect("a server");
    (bench, made.id)
}

async fn end_of(bench: &Bench, id: &str) -> Timestamp {
    let end = bench.akash.prove_end(id).await.expect("an answer");
    end.expect("an end")
}

#[tokio::test]
async fn a_server_is_gone_only_when_the_network_says_so() {
    let (bench, id) = started().await;
    let since = bench.hands.read();
    assert_eq!(bench.akash.is_gone(&id, &[], since).await, Ok(false));
    bench.akash.end(&id, &[]).await.expect("ended");
    assert_eq!(bench.akash.is_gone(&id, &[], since).await, Ok(true));
    assert_eq!(bench.akash.look(&id).await, Ok(None));
    // Twice is the same as once.
    bench.akash.end(&id, &[]).await.expect("ended before");

    // "There is none" also comes when the key may not see it.
    bench.see(|world| world.there = None);
    let why = bench.akash.is_gone(&id, &[], since).await.expect_err("404");
    assert_eq!(why.kind, FailureKind::NotAllowed);
    bench.akash.look(&id).await.expect_err("404");
}

/// The network never takes such a lease on to `closed`.
#[tokio::test]
async fn a_server_whose_money_was_used_up_is_gone() {
    let (bench, id) = started().await;
    let now = bench.hands.read();
    bench.see(|world| {
        let there = world.there.as_mut().expect("a deployment");
        there.closed = Some(now);
        there.lease.as_mut().expect("a lease").ended = Some("insufficient_funds");
    });
    assert_eq!(bench.akash.is_gone(&id, &[], now).await, Ok(true));
    bench.akash.end(&id, &[]).await.expect("ended before");
}

#[tokio::test]
async fn a_server_that_its_provider_took_away_does_not_run_and_is_not_gone() {
    let (bench, id) = started().await;
    let (now, end) = (bench.hands.read(), end_of(&bench, &id).await);
    bench.see(|world| {
        let there = world.there.as_mut().expect("a deployment");
        there.lease.as_mut().expect("a lease").ended = Some("closed");
    });
    assert_eq!(bench.akash.look(&id).await, Ok(None));
    bench
        .akash
        .move_end(&id, end + SignedDuration::from_hours(2))
        .await
        .expect_err("no server");
    assert_eq!(end_of(&bench, &id).await, end);
    // Its deposit is still there.
    assert_eq!(bench.akash.is_gone(&id, &[], now).await, Ok(false));
    bench.akash.end(&id, &[]).await.expect("ended");
    assert_eq!(bench.akash.is_gone(&id, &[], now).await, Ok(true));
}

#[tokio::test]
async fn each_deployment_is_listed_also_with_a_region_that_nobody_knows() {
    let (bench, _) = started().await;
    for (own, asked, count) in [
        (None, "anywhere", 1),
        (None, "eu-west", 0),
        (Some("eu-west"), "anywhere", 0),
        (Some("eu-west"), "eu-west", 1),
        (Some("us-west-9"), "anywhere", 1),
        (Some("us-west-9"), "eu-west", 0),
    ] {
        bench.see(|world| world.region = own);
        let all = bench.akash.everything(asked).await.expect("a list");
        assert_eq!(all.len(), count, "{own:?} in {asked}");
    }
}

#[tokio::test]
async fn nothing_of_somebody_else_is_ever_closed() {
    let (bench, id) = started().await;
    let other = id.replace(OWNER, "akash1somebodyelse");
    bench
        .akash
        .end(&other, &[])
        .await
        .expect_err("another owner");
    bench
        .akash
        .end(&id, &["disk".to_owned()])
        .await
        .expect_err("no part of it");
    let closed = bench.see(|world| {
        world
            .there
            .as_ref()
            .is_some_and(|there| there.closed.is_some())
    });
    assert!(!closed);
}

#[tokio::test]
async fn a_server_without_anyrig_is_closed_at_its_end() {
    let (bench, id) = started().await;
    let since = bench.hands.read();
    let end = end_of(&bench, &id).await;
    bench.hands.turn(end.duration_since(since));
    assert_eq!(bench.akash.is_gone(&id, &[], since).await, Ok(true));
}

#[tokio::test]
async fn an_extension_goes_up_by_whole_hours_and_never_past_what_was_asked() {
    let (bench, id) = started().await;
    let old = end_of(&bench, &id).await;
    let hour = SignedDuration::from_hours(1);
    bench
        .akash
        .move_end(&id, old + hour - SignedDuration::from_secs(1))
        .await
        .expect_err("no whole hour");
    assert_eq!(end_of(&bench, &id).await, old);
    // The answer is lost after it was done, and the total is not raised again.
    let path = "/v2/deployment-settings";
    bench.see(|world| world.breaks.push(("PATCH", path, Break::CutAfter, false)));
    bench
        .akash
        .move_end(&id, old + SignedDuration::from_mins(90))
        .await
        .expect("moved");
    assert_eq!(end_of(&bench, &id).await, old + hour);
    // More than 48 hours take several steps.
    bench
        .akash
        .move_end(&id, old + SignedDuration::from_hours(100))
        .await
        .expect("moved");
    assert_eq!(
        end_of(&bench, &id).await,
        old + SignedDuration::from_hours(100)
    );
}

#[tokio::test]
async fn a_deployment_without_a_limit_has_no_end() {
    let (bench, id) = started().await;
    bench.see(|world| world.there.as_mut().expect("a deployment").hours = None);
    assert_eq!(bench.akash.prove_end(&id).await, Ok(None));
    let later = bench.hands.read() + SignedDuration::from_hours(9);
    bench
        .akash
        .move_end(&id, later)
        .await
        .expect_err("no end to move");
}

#[tokio::test]
async fn the_bill_names_the_deployment_and_its_tag() {
    let (bench, id) = started().await;
    bench.hands.turn(SignedDuration::from_hours(1));
    bench.akash.end(&id, &[]).await.expect("ended");
    let bill = async || {
        let billing = bench.akash.billing().expect("a bill");
        let (from, until) = ("2026-12-25".parse(), "2026-12-26".parse());
        billing
            .bill(from.expect("a day"), until.expect("a day"))
            .await
            .expect("a bill")
    };
    // The Console knows that it is not open any more, and has not read in yet that it closed.
    let first = bill().await;
    assert_eq!(first.lines, []);
    assert!(first.counted_until.expect("a time") < bench.hands.read());
    assert!(!first.is_final);

    // On the next day the whole time of the bill is over, and one may still have closed a moment ago.
    bench.hands.turn(SignedDuration::from_hours(12));
    let bill = bill().await;
    assert_eq!(bill.lines.len(), 1, "deployment {DSEQ}");
    assert_eq!(bill.lines[0].amount.micros(), 1000);
    assert_eq!(bill.lines[0].tag, Some(super::tag()));
    assert!(!bill.is_final);
}
