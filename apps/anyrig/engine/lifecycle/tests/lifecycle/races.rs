//! Two programs that want the same money at the same moment. Exactly one of them gets it.

use std::{path::PathBuf, sync::Barrier, thread, time::Duration};

use anyrig_base::{child::Child, steps};
use anyrig_lifecycle::Outcome;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use jiff::SignedDuration;

use crate::{
    crashes::{at, rig_of_the_parent},
    rig::{HOURS, Rig, request},
};

/// Room for one server of four hours, which cost 1.44, and not for two.
const FOR_ONE: &str = "[caps]\nday = 2\n";
const THREADS: usize = 4;

/// Runs `work` in every thread at the same moment, each with a home of its own opened.
pub(crate) fn together<T: Send>(
    rig: &Rig,
    threads: usize,
    work: impl Fn(&Rig, usize) -> T + Sync,
) -> Vec<T> {
    let (gate, root) = (Barrier::new(threads), rig.home.root());
    thread::scope(|scope| {
        let all: Vec<_> = (0..threads)
            .map(|which| {
                let (gate, work) = (&gate, &work);
                scope.spawn(move || {
                    let rig = Rig::at(root);
                    gate.wait();
                    work(&rig, which)
                })
            })
            .collect();
        all.into_iter()
            .map(|one| one.join().expect("no panic"))
            .collect()
    })
}

pub(crate) fn wait_for<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime")
        .block_on(work)
}

fn start(rig: &Rig) -> Result<Record, Refusal> {
    wait_for(rig.life().start(&request())).map(|started| started.record)
}

/// The one that got through. Every other one was refused by the cap.
fn only_one<T: std::fmt::Debug>(results: Vec<Result<T, Refusal>>) -> T {
    let (mut through, refused): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
    assert_eq!(through.len(), 1, "{refused:?}");
    for one in refused {
        assert_eq!(one.expect_err("refused").cause, Cause::CapReached);
    }
    through.remove(0).expect("it got through")
}

#[test]
fn of_starts_at_the_same_moment_only_as_many_get_through_as_there_is_room_for() {
    let rig = Rig::with_caps(FOR_ONE, "");
    for round in 1..=30 {
        let id = only_one(together(&rig, THREADS, |rig, _| start(rig))).id;
        assert_eq!(rig.fake.starts(), round, "nobody else asked the provider");
        wait_for(rig.life().end(&id)).expect("ended");
        // It counts no more by the next round.
        rig.fake.pass_time(SignedDuration::from_hours(30));
    }
}

#[test]
fn of_extensions_at_the_same_moment_only_one_gets_the_last_money() {
    // Two servers of four hours take 2.88, and one hour more for one of them takes 0.36.
    let rig = Rig::with_caps("[caps]\nday = 3.3\n", "");
    for _ in 0..15 {
        let ids: Vec<RecordId> = (0..2).map(|_| start(&rig).expect("room").id).collect();
        let end = rig.end_time(HOURS + 1);
        only_one(together(&rig, 2, |rig, which| {
            wait_for(rig.life().extend(&ids[which], end))
        }));
        for id in &ids {
            wait_for(rig.life().end(id)).expect("ended");
        }
        rig.fake.pass_time(SignedDuration::from_hours(30));
    }
}

#[test]
fn child_races() {
    if let Some(rig) = rig_of_the_parent() {
        steps::reached("race.ready");
        if let Err(refusal) = start(&rig) {
            assert_eq!(refusal.cause, Cause::CapReached, "{refusal:?}");
        }
    }
}

#[test]
fn of_two_programs_at_the_same_moment_one_gets_through() {
    let rig = Rig::with_caps(FOR_ONE, "");
    for round in 1..=12 {
        let children = [0, 1].map(|which| {
            let folder = rig.folder().join(format!("steps-{which}"));
            std::fs::create_dir_all(&folder).expect("a folder");
            Child::start(
                "races::child_races",
                "race.ready",
                &folder,
                &[("TEST_HOME", rig.home.root().as_os_str())],
            )
        });
        thread::scope(|scope| {
            for child in children {
                scope.spawn(|| assert!(child.go(), "through, or refused by the cap"));
            }
        });
        assert_eq!(rig.fake.starts(), round, "one of them asked the provider");
        let open: Vec<_> = rig.records().into_iter().filter(Record::is_open).collect();
        let server = open.iter().find(|one| one.server().is_some());
        let id = &server.expect("a server").id;
        assert_eq!(open.len(), 2, "one server and its reservation: {open:?}");
        wait_for(rig.life().end(id)).expect("ended");
        rig.fake.pass_time(SignedDuration::from_hours(30));
    }
}

/// The first program has found room and not written it down yet. The second one has to wait for it.
#[test]
fn a_start_waits_for_one_that_is_just_taking_the_money() {
    let rig = Rig::with_caps(FOR_ONE, "");
    let root = PathBuf::from(rig.home.root());
    let first = at(&rig, "starts", "store.commit");
    let second = thread::spawn(move || start(&Rig::at(&root)));
    thread::sleep(Duration::from_millis(200));
    assert!(!second.is_finished(), "nobody can tell yet what is left");
    assert!(first.go());
    let refusal = second.join().expect("no panic").expect_err("no room left");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert_eq!(rig.fake.starts(), 1);
    wait_for(rig.life().end(&rig.only_server())).expect("ended");

    // Killed in the middle of that, the first one leaves nothing, and the money is free again.
    let rig = Rig::with_caps(FOR_ONE, "");
    at(&rig, "starts", "store.commit").kill();
    assert_eq!(rig.records(), []);
    let id = start(&rig).expect("room").id;
    wait_for(rig.life().end(&id)).expect("ended");
}

#[test]
fn a_start_killed_before_it_asked_the_provider_keeps_its_money() {
    let rig = Rig::with_caps(FOR_ONE, "");
    at(&rig, "starts", "start.recorded").kill();
    assert_eq!(rig.fake.starts(), 0);
    let refusal = start(&rig).expect_err("nobody can tell whether it was asked");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(
        refusal.message.contains("$1.44 is set aside"),
        "{refusal:?}"
    );
    rig.fake
        .pass_time(SignedDuration::from_hours(HOURS) + SignedDuration::from_mins(1));
    assert_eq!(wait_for(rig.recover()), [Outcome::Ended]);
    rig.assert_settled();
}
