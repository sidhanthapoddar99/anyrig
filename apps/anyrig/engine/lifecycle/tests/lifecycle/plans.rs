//! What is said before anybody agrees: the same numbers and refusals as the real thing, and nothing written.

use anyrig_fake::{Operation, PRICE, Trouble};
use anyrig_lifecycle::{Ended, Request, SHORTEST};
use anyrig_types::{cause::Cause, money::Usd};
use jiff::SignedDuration;

use crate::rig::{ACCOUNT, HOURS, Rig, request};

fn hours(hours: u64) -> Usd {
    Usd::from_micros(PRICE.micros() * hours)
}

#[tokio::test]
async fn a_plan_says_what_the_start_then_says_and_writes_nothing() {
    let rig = Rig::with_caps("[caps]\nday = 5\n", "month = 9\n");
    // The plan asks for prices alone, so a login that does not work is no reason yet.
    rig.fake.make_trouble(Operation::Account, Trouble::NoLogin);
    let plan = rig.life().quote(&request()).await.expect("a plan");
    assert_eq!(rig.records(), []);
    assert_eq!(rig.home.proofs().expect("read"), []);
    assert!(
        !rig.home
            .root()
            .join("locks")
            .join(plan.record.id.as_str())
            .exists()
    );
    assert_eq!((plan.is_reused, plan.most), (false, Some(hours(4))));
    let left: Vec<_> = plan.rooms.iter().map(|room| room.left).collect();
    assert_eq!(
        left,
        [
            Usd::parse("3.56").expect("money"),
            Usd::parse("7.56").expect("money")
        ]
    );

    rig.life().start(&request()).await.expect_err("the login");
    let started = rig.life().start(&request()).await.expect("started");
    assert_eq!((started.most, &started.rooms), (plan.most, &plan.rooms));
    rig.life().end(&started.record.id).await.expect("ended");
}

#[tokio::test]
async fn a_plan_refuses_what_the_start_refuses() {
    let long = SignedDuration::from_hours(30);
    let none = Rig::with_caps("", "");
    let small = Rig::with_caps("[caps]\nday = 1\n", "");
    let plain = Rig::new();
    for (rig, request, cause) in [
        (&none, request(), Cause::NoCap),
        (&small, request(), Cause::CapReached),
        (
            &plain,
            Request {
                time: long,
                ..request()
            },
            Cause::CapReached,
        ),
        (
            &plain,
            Request {
                max_usd: Some(hours(3)),
                ..request()
            },
            Cause::CapReached,
        ),
        (
            &plain,
            Request {
                region: "mars-1".to_owned(),
                ..request()
            },
            Cause::WrongRegion,
        ),
        (
            &plain,
            Request {
                key: Some(String::new()),
                ..request()
            },
            Cause::Usage,
        ),
    ] {
        let plan = rig.life().quote(&request).await.expect_err("no plan");
        let start = rig.life().start(&request).await.expect_err("no start");
        assert_eq!((plan.cause, &plan), (cause, &start));
        assert_eq!((rig.fake.starts(), rig.records()), (0, Vec::new()));
    }
}

#[tokio::test]
async fn nothing_is_rented_for_less_than_an_hour() {
    let rig = Rig::new();
    let of = |time| Request { time, ..request() };
    for time in [
        SHORTEST - SignedDuration::from_secs(1),
        SignedDuration::ZERO,
        SignedDuration::from_hours(-2),
    ] {
        for refusal in [
            rig.life().quote(&of(time)).await.map(drop),
            rig.life().start(&of(time)).await.map(drop),
        ] {
            assert_eq!(
                refusal.expect_err("too short").cause,
                Cause::Usage,
                "{time}"
            );
        }
    }
    assert_eq!(rig.records(), []);
    let id = rig.start(&of(SHORTEST)).await;
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn a_plan_for_a_key_that_has_a_server_names_that_server() {
    let rig = Rig::with_caps("[caps]\nday = 2\n", "");
    let keyed = Request {
        key: Some("one".to_owned()),
        ..request()
    };
    let id = rig.start(&keyed).await;
    // There is no room for a second one, and none is needed.
    let plan = rig.life().quote(&keyed).await.expect("a plan");
    assert!(plan.is_reused);
    assert_eq!(
        (plan.record.id, plan.most, plan.rooms),
        (id.clone(), Some(hours(4)), Vec::new())
    );
    let other = Request {
        time: SignedDuration::from_hours(5),
        ..keyed
    };
    let refusal = rig.life().quote(&other).await.expect_err("another request");
    assert_eq!(refusal.cause, Cause::KeyTaken);
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn a_plan_for_a_later_end_says_what_the_extension_then_says() {
    let mut rig = Rig::with_caps("[caps]\nday = 5\n", "");
    let id = rig.start(&request()).await;
    let (old, new) = (rig.end_time(HOURS), rig.end_time(HOURS + 2));
    let records = rig.records();
    // Only this computer is asked.
    for operation in [Operation::Account, Operation::Look, Operation::ProveEnd] {
        rig.fake.make_trouble(operation, Trouble::Offline);
    }
    let plan = rig.life().quote_extension(&id, new).expect("a plan");
    assert_eq!(rig.records(), records);
    assert_eq!(
        (plan.old_end, plan.most, plan.adds),
        (old, hours(6), hours(2))
    );
    assert_eq!(plan.rooms[0].left, Usd::parse("2.84").expect("money"));
    let server = plan.record.server().expect("a server");
    assert_eq!((server.proved_end, server.reserved_end), (Some(old), new));
    for end in [old, rig.end_time(1)] {
        let refusal = rig.life().quote_extension(&id, end).expect_err("no later");
        assert_eq!(refusal.cause, Cause::Usage);
    }
    let refusal = rig
        .life()
        .quote_extension(&id, rig.end_time(20))
        .expect_err("no room");
    assert_eq!(refusal.cause, Cause::CapReached);

    // Each of the three troubles stops one try.
    for _ in 0..3 {
        let refusal = rig.life().extend(&id, new).await.expect_err("offline");
        assert_eq!(refusal.cause, Cause::Unreachable);
    }
    let longer = rig.life().extend(&id, new).await.expect("extended");
    assert_eq!((longer.old_end, longer.most), (old, hours(6)));
    rig.configure(&format!("[caps]\nday = 1000\n{ACCOUNT}"));
    let server = rig.server(&id);
    assert_eq!((server.proved_end, server.reserved_end), (Some(new), new));
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn an_end_says_whether_the_server_was_gone_before() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    assert_eq!(rig.life().end(&id).await, Ok(Ended::Now));
    assert_eq!(rig.life().end(&id).await, Ok(Ended::Before));
    let id = rig.start(&request()).await;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
    assert_eq!(
        rig.life().end(&id).await,
        Ok(Ended::Before),
        "its own timer was first"
    );
    rig.assert_settled();
}
