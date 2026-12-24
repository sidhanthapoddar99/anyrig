//! A request key gives the same server back, whoever asks at the same moment, and never makes two.

use std::{thread, time::Duration};

use anyrig_base::{child::Child, steps};
use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Lifecycle, Outcome, Request, Started};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::SignedDuration;

use crate::{
    crashes::rig_of_the_parent,
    races::{together, wait_for},
    rig::{ACCOUNT, HOURS, Rig, request},
};

/// Room for one server of four hours, which cost 1.44, and not for two.
const FOR_ONE: &str = "[caps]\nday = 2\n";
const AT_ONCE: usize = 10;

fn keyed(key: &str) -> Request {
    Request {
        key: Some(key.to_owned()),
        ..request()
    }
}

/// The program that the parent stops at some step of its start.
#[test]
fn child_asks() {
    if let Some(rig) = rig_of_the_parent() {
        steps::reached("race.ready");
        wait_for(rig.life().start(&keyed("one"))).expect("a server");
    }
}

fn asks(rig: &Rig, which: usize, step: &str) -> Child {
    let folder = rig.folder().join(format!("steps-{which}"));
    std::fs::create_dir_all(&folder).expect("a folder");
    let vars = [("TEST_HOME", rig.home.root().as_os_str())];
    Child::start("keys::child_asks", step, &folder, &vars)
}

/// Asked again, and refused without a word to the provider and without a new record.
async fn refused(rig: &Rig, request: &Request) -> Refusal {
    let (records, starts) = (rig.records(), rig.fake.starts());
    let refusal = rig.life().start(request).await.expect_err("no server");
    assert_eq!(rig.records(), records, "a refusal writes nothing");
    assert_eq!(rig.fake.starts(), starts, "the provider was not asked");
    refusal
}

fn only_open(rig: &Rig) -> RecordId {
    let records = rig.records().into_iter();
    let open: Vec<_> = records
        .filter(|one| one.is_open() && one.server().is_some())
        .collect();
    assert_eq!(open.len(), 1, "{open:?}");
    open[0].id.clone()
}

#[tokio::test]
async fn the_same_request_gives_the_same_server_and_takes_no_money() {
    // There is no room for a second one, and a repeat needs none.
    let rig = Rig::with_caps(FOR_ONE, "");
    let id = rig.start(&keyed("one")).await;
    let records = rig.records();
    let again = Request {
        // Words for people, and a limit on starting.
        name: "another name".to_owned(),
        description: "worded anew".to_owned(),
        max_usd: Usd::parse("0.01"),
        ..keyed("one")
    };
    rig.fake.pass_time(SignedDuration::from_hours(1));
    for request in [keyed("one"), again] {
        let Started {
            record, is_reused, ..
        } = rig.life().start(&request).await.expect("it is there");
        assert_eq!(record.id, id);
        assert!(is_reused);
    }
    assert_eq!(rig.records(), records, "nothing was written");
    assert_eq!(rig.fake.starts(), 1);
    // Without the key, or with another one, it is a request like any other.
    for request in [request(), keyed("two")] {
        assert_eq!(refused(&rig, &request).await.cause, Cause::CapReached);
    }
    // An extension moves the end and not what was asked for.
    rig.life()
        .extend(&id, rig.end_time(HOURS))
        .await
        .expect("room for one more hour");
    let again = rig.life().start(&keyed("one")).await.expect("there still");
    assert_eq!(again.record.id, id);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn another_request_with_the_same_key_is_refused_and_says_what_differs() {
    let mut rig = Rig::new();
    let other = "[accounts.other]\nprovider = \"fake\"\nprofile = \"other\"\n";
    rig.configure(&format!("[caps]\nday = 1000\n{ACCOUNT}{other}"));
    let id = rig.start(&keyed("one")).await;
    let mut labelled = keyed("one");
    labelled.labels.insert("run".to_owned(), "2".to_owned());
    for (request, says) in [
        (
            labelled,
            r#"labels was {"kind": "test"} and is {"kind": "test", "run": "2"} now"#,
        ),
        (
            Request {
                time: SignedDuration::from_mins(90),
                ..keyed("one")
            },
            "time was 4h and is 1h 30m now",
        ),
        (
            Request {
                project: Some("none".to_owned()),
                ..keyed("one")
            },
            r#"project was none and is "none" now"#,
        ),
        (
            Request {
                profile: "other".to_owned(),
                ..keyed("one")
            },
            r#"profile was "test" and is "other" now"#,
        ),
    ] {
        let refusal = refused(&rig, &request).await;
        assert_eq!(refusal.cause, Cause::KeyTaken);
        assert!(refusal.message.contains(id.as_str()), "{refusal:?}");
        assert!(
            refusal.message.ends_with(&format!("differently: {says}")),
            "{refusal:?}"
        );
    }
    // The same profile opens another account now, and the server is not there.
    rig.fake.switch_account("account-2");
    let refusal = refused(&rig, &keyed("one")).await;
    assert_eq!(refusal.cause, Cause::KeyTaken);
    assert!(refusal.message.contains("account-2"), "{refusal:?}");
    rig.fake.switch_account("account-1");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_key_belongs_to_the_one_who_asked_with_it() {
    let rig = Rig::new();
    let id = rig.start(&keyed("one")).await;
    let mut theirs = rig
        .records()
        .into_iter()
        .find(|one| one.id == id)
        .expect("it is there");
    theirs.requester = NodeId::from_key_hash(&[7; 32]);
    rig.store
        .write(|write| write.put(&theirs))
        .expect("written");
    let ours = rig.start(&keyed("one")).await;
    assert_ne!(ours, id);
    assert_eq!(rig.fake.starts(), 2);
    for id in [id, ours] {
        rig.life().end(&id).await.expect("ended");
    }
    rig.assert_settled();
}

#[tokio::test]
async fn a_key_that_can_only_be_a_mistake_is_refused() {
    let rig = Rig::new();
    for key in ["", "  ", "one\ntwo", &"x".repeat(201)] {
        assert_eq!(refused(&rig, &keyed(key)).await.cause, Cause::Usage);
    }
}

#[tokio::test]
async fn a_server_that_is_gone_frees_its_key() {
    let rig = Rig::new();
    let ended = rig.start(&keyed("one")).await;
    rig.life().end(&ended).await.expect("ended");
    let second = rig.start(&keyed("one")).await;
    assert_ne!(second, ended);
    // This one ends by itself, and nobody has written that down.
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
    let third = rig.start(&keyed("one")).await;
    assert_ne!(third, second);
    assert_eq!(rig.server(&second).state, ServerState::Gone);
    // The provider said no, so there never was a server.
    rig.life().end(&third).await.expect("ended");
    rig.fake.make_trouble(Operation::Start, Trouble::NoCapacity);
    let refusal = rig.life().start(&keyed("one")).await.expect_err("no room");
    assert_eq!(refusal.cause, Cause::NoCapacity);
    let fourth = rig.start(&keyed("one")).await;
    rig.life().end(&fourth).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_server_in_an_unclear_state_keeps_its_key_and_starts_nothing() {
    for (step, says) in [
        ("start.recorded", "nobody knows yet whether it did start"),
        ("start.asked", "nobody knows yet whether it did start"),
        ("start.id-written", "nobody knows yet whether it did start"),
        ("start.pending", "never proved that it ends by itself"),
        ("start.marked", "never proved that it ends by itself"),
    ] {
        let rig = Rig::new();
        asks(&rig, 0, step).kill();
        let refusal = refused(&rig, &keyed("one")).await;
        assert_eq!(refusal.cause, Cause::NotHealthy, "{step}");
        assert!(refusal.message.contains(says), "{step}: {refusal:?}");
        let first = rig.only_server();
        assert!(refusal.message.contains(first.as_str()), "{refusal:?}");
        // Settled by the next command, and then the key is free.
        if step == "start.recorded" {
            rig.fake.pass_time(SignedDuration::from_hours(HOURS + 1));
        }
        assert_eq!(rig.recover().await, [Outcome::Ended], "{step}");
        let second = rig.start(&keyed("one")).await;
        assert_ne!(second, first);
        rig.life().end(&second).await.expect("ended");
        rig.assert_settled();
    }
}

#[tokio::test]
async fn a_server_that_ends_or_should_have_ended_is_not_given_back() {
    let rig = Rig::new();
    let id = rig.start(&keyed("one")).await;
    for _ in 0..30 {
        rig.fake.make_trouble(Operation::End, Trouble::Hangs);
    }
    rig.life().end(&id).await.expect_err("it hangs");
    let refusal = refused(&rig, &keyed("one")).await;
    assert_eq!(refusal.cause, Cause::NotHealthy);
    assert!(refusal.message.contains("is being ended"), "{refusal:?}");
    rig.fake.finish_deletions();
    assert_eq!(rig.recover().await, [Outcome::Ended]);

    let id = rig.start(&keyed("one")).await;
    let provider_id = rig.server(&id).provider_id.expect("an ID");
    rig.fake.break_timer(&provider_id);
    rig.fake.pass_time(SignedDuration::from_hours(HOURS));
    let refusal = refused(&rig, &keyed("one")).await;
    assert_eq!(refusal.cause, Cause::NotHealthy);
    assert!(refusal.message.contains("past its end"), "{refusal:?}");
    rig.life().end(&id).await.expect("ended");

    // It is gone, and its disk still bills.
    rig.fake.let_disks_stay();
    let id = rig.start(&keyed("one")).await;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS - 1));
    rig.fake
        .end_in_console(&rig.server(&id).provider_id.expect("an ID"));
    let refusal = refused(&rig, &keyed("one")).await;
    assert_eq!(refusal.cause, Cause::NotHealthy);
    assert!(refusal.message.contains("no longer runs"), "{refusal:?}");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_repeat_waits_for_the_first_start_and_not_for_ever() {
    for step in ["start.recorded", "start.asked", "start.marked"] {
        let rig = Rig::new();
        let first = asks(&rig, 0, step);
        let hasty = Lifecycle {
            patience: Duration::from_millis(120),
            ..rig.life()
        };
        let refusal = hasty.start(&keyed("one")).await.expect_err("at work");
        assert_eq!(refusal.cause, Cause::Busy, "{step}");
        let id = rig.only_server();
        assert!(refusal.message.contains(id.as_str()), "{refusal:?}");
        // Another request needs no wait to be told apart.
        let mut other = keyed("one");
        other.time = SignedDuration::from_hours(1);
        let refusal = hasty.start(&other).await.expect_err("another one");
        assert_eq!(refusal.cause, Cause::KeyTaken, "{step}");

        let root = rig.home.root().to_owned();
        let second = thread::spawn(move || {
            let rig = Rig::at(&root);
            wait_for(rig.life().start(&keyed("one")))
        });
        thread::sleep(Duration::from_millis(150));
        assert!(!second.is_finished(), "{step}: it waits");
        assert!(first.go(), "{step}");
        let second = second.join().expect("no panic").expect("the same one");
        assert_eq!((second.record.id, second.is_reused), (id.clone(), true));
        assert_eq!(rig.fake.starts(), 1);
        rig.life().end(&id).await.expect("ended");
        rig.assert_settled();
    }
}

#[test]
fn ten_requests_at_the_same_moment_make_one_server() {
    let rig = Rig::new();
    for round in 1..=20 {
        let results = together(&rig, AT_ONCE, |rig, _| {
            wait_for(rig.life().start(&keyed("one"))).expect("a server")
        });
        let id = only_open(&rig);
        assert!(results.iter().all(|one| one.record.id == id));
        let new = results.iter().filter(|one| !one.is_reused).count();
        assert_eq!(new, 1, "round {round}: one of them started it");
        assert_eq!(rig.fake.starts(), round, "round {round}");
        wait_for(rig.life().end(&id)).expect("ended");
    }
    rig.assert_settled();
}

/// The provider refuses the first of them. The key is free then, and one of the others starts it.
#[test]
fn when_the_first_of_ten_fails_another_one_starts_the_server() {
    let rig = Rig::new();
    for round in 1..=10 {
        rig.fake.make_trouble(Operation::Start, Trouble::NoCapacity);
        let results = together(&rig, AT_ONCE, |rig, _| {
            wait_for(rig.life().start(&keyed("one")))
        });
        let (good, bad): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
        assert_eq!((good.len(), bad.len()), (AT_ONCE - 1, 1), "{bad:?}");
        assert_eq!(rig.fake.starts(), round, "round {round}");
        wait_for(rig.life().end(&only_open(&rig))).expect("ended");
    }
    rig.assert_settled();
}

#[test]
fn two_programs_at_the_same_moment_make_one_server() {
    let rig = Rig::new();
    for round in 1..=10 {
        let children = [0, 1].map(|which| asks(&rig, which, "race.ready"));
        thread::scope(|scope| {
            for child in children {
                scope.spawn(|| assert!(child.go(), "both get a server"));
            }
        });
        assert_eq!(rig.fake.starts(), round, "one of them asked the provider");
        wait_for(rig.life().end(&only_open(&rig))).expect("ended");
    }
    rig.assert_settled();
}

/// The first has looked for the key and not written it down yet. The second has to see it all the same.
#[test]
fn nobody_gets_between_the_look_and_the_write() {
    let rig = Rig::new();
    let first = asks(&rig, 0, "store.commit");
    let root = rig.home.root().to_owned();
    let second = thread::spawn(move || {
        let rig = Rig::at(&root);
        wait_for(rig.life().start(&keyed("one")))
    });
    thread::sleep(Duration::from_millis(200));
    assert!(!second.is_finished(), "nobody can tell yet whose key it is");
    assert!(first.go());
    let Started {
        record, is_reused, ..
    } = second.join().expect("no panic").expect("the same one");
    assert!(is_reused);
    assert_eq!(rig.fake.starts(), 1);
    wait_for(rig.life().end(&record.id)).expect("ended");
    let servers = rig
        .records()
        .into_iter()
        .filter(|one: &Record| one.server().is_some());
    assert_eq!(servers.count(), 1);
    rig.assert_settled();
}
