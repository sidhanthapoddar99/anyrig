//! Several servers that one request starts: together under the caps or not at all, each with an end of its own.

use std::{collections::BTreeSet, time::Duration};

use anyrig_base::child::Child;
use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Lifecycle, Outcome, Request, Size, StartedGroup, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::{Group, ServerState},
};
use jiff::SignedDuration;

use crate::{
    crashes::rig_of_the_parent,
    races::{together, wait_for},
    rig::{Rig, request},
};

/// Room for two servers of four hours, which cost 1.44 each, and not for three.
const FOR_TWO: &str = "[caps]\nday = 3\n";
const EACH: Usd = Usd::from_micros(1_440_000);
const THREADS: usize = 4;

const fn size(count: u32, at_least: u32) -> Size {
    Size { count, at_least }
}

fn keyed() -> Request {
    Request {
        key: Some("one".to_owned()),
        ..request()
    }
}

async fn start(rig: &Rig, request: &Request, size: Size) -> Result<StartedGroup, Refusal> {
    let stop = Stop::default();
    rig.life().start_group(request, Some(size), &stop).await
}

fn ids(servers: &[Record]) -> Vec<RecordId> {
    servers.iter().map(|one| one.id.clone()).collect()
}

fn open_servers(rig: &Rig) -> Vec<RecordId> {
    let records = rig.records().into_iter();
    let open = records.filter(|one| one.is_open() && one.server().is_some());
    open.map(|one| one.id).collect()
}

async fn end_all(rig: &Rig) {
    for id in open_servers(rig) {
        rig.life().end(&id).await.expect("ended");
    }
    rig.assert_settled();
}

#[tokio::test]
async fn three_with_room_for_two_start_none_or_two_as_was_said_before() {
    let rig = Rig::with_caps(FOR_TWO, "");
    let refusal = start(&rig, &request(), size(3, 3))
        .await
        .expect_err("no room for three");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(
        refusal.message.starts_with("Only 2 of 3 servers have room"),
        "{refusal:?}"
    );
    assert_eq!((rig.records(), rig.fake.starts()), (Vec::new(), 0));
    let locks = std::fs::read_dir(rig.home.root().join("locks")).expect("read");
    let locks = locks.map(|one| one.expect("a file").file_name().into_string());
    let of_servers = locks.filter(|name| name.as_ref().is_ok_and(|it| it.starts_with("rec_")));
    assert_eq!(of_servers.count(), 0, "a refusal leaves no lock behind");

    let two = start(&rig, &request(), size(3, 2))
        .await
        .expect("two will do");
    assert_eq!(two.servers.len(), 2);
    assert_eq!(two.failed, []);
    assert_eq!(two.why_not_all.expect("said").cause, Cause::CapReached);
    assert_eq!(two.most, EACH.checked_add(EACH));
    assert_eq!(rig.fake.starts(), 2);
    assert_eq!(rig.fake.left().len(), 2);
    end_all(&rig).await;
}

#[tokio::test]
async fn a_quote_says_what_the_start_then_does_and_writes_nothing() {
    let rig = Rig::with_caps(FOR_TWO, "");
    let quote = rig.life().quote_group(&request(), Some(size(3, 1))).await;
    let quote = quote.expect("two have room");
    assert_eq!((rig.records(), rig.fake.starts()), (Vec::new(), 0));
    let started = start(&rig, &request(), size(3, 1)).await.expect("two");
    let named = |servers: &[Record]| -> Vec<_> {
        let what = |one: &Record| (one.name.clone(), one.labels.clone());
        servers.iter().map(what).collect()
    };
    assert_eq!(named(&quote.servers), named(&started.servers));
    assert_eq!((quote.most, quote.rooms), (started.most, started.rooms));
    assert_eq!(quote.why_not_all, started.why_not_all);
    end_all(&rig).await;
}

#[tokio::test]
async fn each_server_has_its_own_record_key_proof_and_end() {
    let rig = Rig::new();
    let group = start(&rig, &request(), size(3, 3)).await.expect("three");
    let its = ids(&group.servers);
    assert_eq!(its.iter().collect::<BTreeSet<_>>().len(), 3);
    for (number, one) in (1..).zip(&group.servers) {
        assert_eq!(one.name, format!("trial-{number}"));
        assert_eq!(one.labels[Group::LABEL], "trial");
        assert_eq!(one.labels["kind"], "test");
        let server = one.server().expect("a server");
        let place = server.group.as_ref().expect("its place");
        assert_eq!((place.number, place.asked), (number, 3));
        assert_eq!((&place.id, place.name.as_str()), (&its[0], "trial"));
        assert_eq!(server.state, ServerState::Proved);
        assert!(rig.home.proof(&one.id).exists());
        assert!(rig.home.keys(&one.id).join("key").exists());
        let provider_id = server.provider_id.as_ref().expect("an ID");
        assert_eq!(rig.fake.end_of(provider_id), server.proved_end);
    }
    let key = |id| std::fs::read(rig.home.keys(id).join("key")).expect("a key");
    let keys = its.iter().map(key);
    assert_eq!(keys.collect::<BTreeSet<_>>().len(), 3, "no key opens two");
    // One of them ends, and the others go on.
    rig.life().end(&its[1]).await.expect("ended");
    assert_eq!(open_servers(&rig), [its[0].clone(), its[2].clone()]);
    assert_eq!(rig.recover().await, [Outcome::Fine, Outcome::Fine]);
    // And they end by themselves.
    rig.fake.pass_time(SignedDuration::from_hours(9));
    assert_eq!(rig.recover().await, [Outcome::HadEnded, Outcome::HadEnded]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_limit_counts_for_all_of_them_together() {
    let rig = Rig::new();
    let limited = |max: &str| Request {
        max_usd: Usd::parse(max),
        ..request()
    };
    let refusal = start(&rig, &limited("4.31"), size(3, 3))
        .await
        .expect_err("three cost 4.32");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(
        refusal.message.contains("3 servers could cost"),
        "{refusal:?}"
    );
    let two = start(&rig, &limited("4.31"), size(3, 2)).await;
    assert_eq!(two.expect("two cost 2.88").servers.len(), 2);
    let all = start(&rig, &limited("4.32"), size(3, 3)).await;
    assert_eq!(all.expect("they fit").servers.len(), 3);
    end_all(&rig).await;
}

#[tokio::test]
async fn a_number_that_makes_no_sense_is_refused() {
    let rig = Rig::new();
    for wrong in [size(0, 0), size(3, 0), size(3, 4), size(51, 1)] {
        let refusal = start(&rig, &request(), wrong).await.expect_err("nonsense");
        assert_eq!(refusal.cause, Cause::Usage, "{wrong:?}");
    }
    assert_eq!(rig.fake.starts(), 0);
}

/// The three ways in which one of three does not come up, with what the others are worth then.
#[tokio::test]
async fn one_that_fails_ends_the_others_or_leaves_them_as_was_said_before() {
    for (trouble, cause) in [
        (Trouble::NoCapacity, Cause::NoCapacity),
        (Trouble::NoTimer, Cause::EndNotProved),
        (Trouble::AnotherHostKey, Cause::HostKey),
    ] {
        let rig = Rig::new();
        rig.fake.make_trouble(Operation::Start, trouble);
        let refusal = start(&rig, &request(), size(3, 3))
            .await
            .expect_err("only two come up");
        assert_eq!(refusal.cause, cause, "{trouble:?}");
        let says = &refusal.message;
        assert!(says.contains("nothing of them is left"), "{says}");
        rig.assert_settled();

        rig.fake.make_trouble(Operation::Start, trouble);
        let group = start(&rig, &request(), size(3, 2)).await;
        let group = group.unwrap_or_else(|why| panic!("{trouble:?}: {why:?}"));
        assert_eq!(group.servers.len(), 2, "{trouble:?}");
        assert_eq!(group.failed.len(), 1, "{trouble:?}");
        assert_eq!(group.failed[0].why.cause, cause, "{trouble:?}");
        assert_eq!(group.most, EACH.checked_add(EACH));
        assert_eq!(open_servers(&rig), ids(&group.servers), "{trouble:?}");
        end_all(&rig).await;
    }
}

/// Starts three where the last to answer never does, and gives it up only once the other two are ready.
async fn two_are_ready_and_the_third_never_is(rig: &mut Rig) -> Refusal {
    rig.limits.connect = Duration::from_secs(1);
    rig.fake.make_trouble(Operation::Start, Trouble::Silent);
    let rig = &*rig;
    let gives_up = async {
        let is_ready = |one: &Record| one.server().is_some_and(|its| its.proved_end.is_some());
        while rig.records().iter().filter(|one| is_ready(one)).count() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        rig.fake.pass_time(rig.limits.boot);
    };
    let request = request();
    let (started, ()) = tokio::join!(start(rig, &request, size(3, 3)), gives_up);
    started.expect_err("only two come up")
}

#[tokio::test]
async fn those_that_were_ready_first_are_ended_too() {
    let mut rig = Rig::new();
    let refusal = two_are_ready_and_the_third_never_is(&mut rig).await;
    assert_eq!(refusal.cause, Cause::NoConnection, "{refusal:?}");
    assert!(refusal.message.contains("All 3 were ended"), "{refusal:?}");
    rig.assert_settled();
}

/// One end that fails holds up no other, and the answer never says that all is well then.
#[tokio::test]
async fn each_one_that_could_not_be_ended_is_named() {
    let mut rig = Rig::new();
    for _ in 0..2 {
        rig.fake.make_trouble(Operation::End, Trouble::NotAllowed);
    }
    let refusal = two_are_ready_and_the_third_never_is(&mut rig).await;
    assert_eq!(refusal.cause, Cause::CannotTell, "{refusal:?}");
    let left = open_servers(&rig);
    assert_eq!(left.len(), 2, "the other one was ended");
    let (_, named) = refusal
        .message
        .split_once("may still run and cost money: ")
        .expect("what is left");
    for id in &left {
        assert!(named.contains(id.as_str()), "{id} is not in {named}");
    }
    end_all(&rig).await;
}

/// The money of a server that may still come stays set aside, and the answer names it.
#[tokio::test]
async fn one_that_nobody_can_tell_about_is_named_and_not_forgotten() {
    let rig = Rig::new();
    let late = Trouble::ShowsUpLate { minutes: 5 };
    rig.fake.make_trouble(Operation::Start, late);
    let refusal = start(&rig, &request(), size(3, 3))
        .await
        .expect_err("nobody can tell");
    assert_eq!(refusal.cause, Cause::CannotTell);
    let left = open_servers(&rig);
    assert_eq!(left.len(), 1, "the other two were ended");
    assert!(refusal.message.contains(left[0].as_str()), "{refusal:?}");
    rig.fake.pass_time(SignedDuration::from_mins(5));
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn the_same_request_gives_the_same_group_and_starts_no_extra_one() {
    let rig = Rig::with_caps(FOR_TWO, "");
    let first = start(&rig, &keyed(), size(2, 2)).await.expect("two");
    let records = rig.records();
    let another_name = Request {
        name: "worded anew".to_owned(),
        max_usd: Usd::parse("0.01"),
        ..keyed()
    };
    for (request, size) in [
        (keyed(), size(2, 2)),
        (keyed(), size(2, 1)),
        (another_name, size(2, 2)),
    ] {
        let again = start(&rig, &request, size).await.expect("they are there");
        assert!(again.is_reused);
        assert_eq!(ids(&again.servers), ids(&first.servers));
        assert_eq!(again.most, first.most);
    }
    assert_eq!((rig.records(), rig.fake.starts()), (records, 2));

    // Another number is another request, and so is one server alone.
    let refusal = start(&rig, &keyed(), size(3, 2)).await.expect_err("three");
    assert_eq!(refusal.cause, Cause::KeyTaken);
    assert!(
        refusal
            .message
            .contains("number of servers was 2 and is 3 now"),
        "{refusal:?}"
    );
    let refusal = rig.life().start(&keyed()).await.expect_err("one alone");
    assert_eq!(refusal.cause, Cause::KeyTaken);

    // With one of them gone, the rest is only given to whom it is enough for.
    rig.life()
        .end(&ids(&first.servers)[0])
        .await
        .expect("ended");
    let refusal = start(&rig, &keyed(), size(2, 2))
        .await
        .expect_err("one left");
    assert_eq!(refusal.cause, Cause::NotHealthy);
    let left = start(&rig, &keyed(), size(2, 1))
        .await
        .expect("one will do");
    assert_eq!(ids(&left.servers), ids(&first.servers[1..]));
    assert_eq!(rig.fake.starts(), 2);

    // Once all are gone the key is free again.
    rig.life()
        .end(&ids(&first.servers)[1])
        .await
        .expect("ended");
    rig.fake.pass_time(SignedDuration::from_hours(30));
    let new = start(&rig, &keyed(), size(2, 2))
        .await
        .expect("two new ones");
    assert!(!new.is_reused);
    assert_eq!(rig.fake.starts(), 4);
    end_all(&rig).await;
}

/// The program that the parent stops at some step of the first of its starts.
#[test]
fn child_starts_two() {
    if let Some(rig) = rig_of_the_parent() {
        wait_for(start(&rig, &keyed(), size(2, 2))).expect("two servers");
    }
}

fn child(rig: &Rig, step: &str) -> Child {
    let vars = [("TEST_HOME", rig.home.root().as_os_str())];
    Child::start("groups::child_starts_two", step, rig.folder(), &vars)
}

/// The answer was lost while the first program was still at work, and the second gets the same two.
#[test]
fn a_repeat_waits_for_the_whole_group_that_is_still_starting() {
    let rig = Rig::with_caps(FOR_TWO, "");
    let first = child(&rig, "start.pending");
    let impatient = Lifecycle {
        patience: Duration::ZERO,
        ..rig.life()
    };
    let stop = Stop::default();
    let early = wait_for(impatient.start_group(&keyed(), Some(size(2, 2)), &stop));
    assert_eq!(early.expect_err("at work").cause, Cause::Busy);
    std::thread::scope(|scope| {
        let again = scope.spawn(|| {
            let rig = Rig::at(rig.home.root());
            wait_for(start(&rig, &keyed(), size(2, 2))).expect("the same two")
        });
        assert!(first.go());
        let again = again.join().expect("no panic");
        assert!(again.is_reused);
        assert_eq!(again.servers.len(), 2);
    });
    assert_eq!(rig.fake.starts(), 2);
    wait_for(end_all(&rig));
}

#[test]
fn a_group_killed_at_any_step_leaves_no_server_that_nobody_finds() {
    for step in [
        "start.recorded",
        "start.keys-made",
        "start.asked",
        "start.pending",
        "start.answered",
        "start.proved",
    ] {
        let rig = Rig::with_caps(FOR_TWO, "");
        child(&rig, step).kill();
        rig.assert_nothing_lost();
        let all = open_servers(&rig);
        assert_eq!(all.len(), 2, "{step}: both are written down at once");
        assert_eq!(
            rig.spent(),
            EACH.checked_add(EACH).expect("small"),
            "{step}"
        );
        // What was asked for and never seen waits until its end. What was started halfway is ended. What was
        // proved is a server like any other, and ends by itself.
        for outcome in wait_for(rig.recover()) {
            let is_known = match &outcome {
                Outcome::Ended | Outcome::Fine => true,
                Outcome::Unsettled(why) => why.cause == Cause::CannotTell,
                _ => false,
            };
            assert!(is_known, "{step}: {outcome:?}");
        }
        rig.fake.pass_time(SignedDuration::from_hours(9));
        wait_for(rig.recover());
        rig.assert_settled();
    }
}

#[tokio::test]
async fn told_to_stop_it_ends_all_of_them() {
    let rig = Rig::new();
    let stop = Stop::default();
    let heard = |_| {
        stop.ask();
    };
    let life = Lifecycle {
        progress: &heard,
        ..rig.life()
    };
    let refusal = life.start_group(&request(), Some(size(3, 1)), &stop).await;
    assert_eq!(refusal.expect_err("stopped").cause, Cause::Stopped);
    assert_eq!(stop.servers().len(), 3);
    rig.assert_settled();
}

/// The caps are asked for a whole group in one change, so two groups never share the room of one.
#[test]
fn groups_at_the_same_moment_never_take_more_room_than_there_is() {
    let rig = Rig::with_caps(FOR_TWO, "");
    for round in 1..=12 {
        let results = together(&rig, THREADS, |rig, which| {
            // Two of them want two or none, and the others take what they get.
            let at_least = if which % 2 == 0 { 2 } else { 1 };
            wait_for(start(rig, &request(), size(3, at_least)))
        });
        let mut started = 0;
        for one in results {
            match one {
                Ok(group) => started += group.servers.len(),
                Err(why) => assert_eq!(why.cause, Cause::CapReached, "{why:?}"),
            }
        }
        assert_eq!(started, 2, "round {round}");
        assert_eq!(rig.fake.left().len(), 2, "round {round}");
        for id in open_servers(&rig) {
            wait_for(rig.life().end(&id)).expect("ended");
        }
        rig.fake.pass_time(SignedDuration::from_hours(30));
    }
    rig.assert_settled();
}
