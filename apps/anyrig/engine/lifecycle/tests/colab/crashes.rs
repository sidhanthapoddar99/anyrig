//! anyrig is killed at every marked step, or never hears the answer to its start. The test program starts itself again
//! as the program that dies.

use std::{env, path::PathBuf};

use anyrig_base::child::{self, Child};
use anyrig_google_colab_stand_in::{Fault, Start};
use anyrig_lifecycle::Outcome;
use anyrig_types::{money::Usd, record::Body, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig};

const START: [&str; 9] = [
    "start.recorded",
    "start.proof-written",
    "start.keys-made",
    "start.asked",
    "start.id-written",
    "start.pending",
    "start.answered",
    "start.marked",
    "start.proved",
];
const EXTEND: [&str; 3] = ["extend.reserved", "extend.moved", "extend.proved"];
const END: [&str; 5] = [
    "end.recorded",
    "end.asked",
    "end.gone",
    "end.closed",
    "end.key-deleted",
];

fn rig_of_the_parent() -> Option<Rig> {
    let folder = || PathBuf::from(env::var_os("TEST_FOLDER").expect("a folder"));
    child::is_child().then(|| Rig::at(&folder()))
}

#[tokio::test]
async fn child_starts() {
    if let Some(rig) = rig_of_the_parent() {
        rig.start("t4").await;
    }
}

#[tokio::test]
async fn child_extends() {
    if let Some(rig) = rig_of_the_parent() {
        let (id, _) = rig.servers().remove(0);
        let end = rig.end_time(HOURS + 1);
        rig.life().extend(&id, end).await.expect("extended");
    }
}

#[tokio::test]
async fn child_ends() {
    if let Some(rig) = rig_of_the_parent() {
        let (id, _) = rig.servers().remove(0);
        rig.life().end(&id).await.expect("ended");
    }
}

/// A program that does `what` and dies at `step`.
fn killed_at(rig: &Rig, what: &str, step: &str) {
    let name = format!("crashes::child_{what}");
    let vars = [("TEST_FOLDER", rig.folder().as_os_str())];
    Child::start(&name, step, rig.folder(), &vars).kill();
}

/// Every session belongs to an open record whose money reaches as far as its end.
fn assert_nothing_lost(rig: &Rig) {
    let sessions = rig.google().sessions();
    assert!(sessions.len() <= 1, "{sessions:?}");
    if !sessions.is_empty() {
        let servers = rig.servers();
        let is_open = |state| state != ServerState::Gone;
        assert!(servers.iter().any(|(_, server)| is_open(server.state)));
    }
}

#[tokio::test]
async fn a_start_killed_at_any_step_leaves_no_session_behind() {
    for step in START {
        let rig = Rig::new();
        killed_at(&rig, "starts", step);
        assert_nothing_lost(&rig);
        let creates = rig.creates();
        let outcome = rig.recover().await;
        match (step, outcome.as_slice()) {
            // Nobody can tell yet whether Google was asked, so the money stays reserved.
            (
                "start.recorded" | "start.proof-written" | "start.keys-made",
                [Outcome::Unsettled(_)],
            ) => {
                rig.clock
                    .pass(SignedDuration::from_hours(HOURS) + SignedDuration::from_mins(1));
                assert_eq!(rig.recover().await, [Outcome::Ended]);
            }
            ("start.proved", [Outcome::Fine]) => {
                let (id, _) = rig.servers().remove(0);
                rig.life().end(&id).await.map(drop).expect("ended");
            }
            ("start.proved", _) => panic!("{outcome:?}"),
            (_, [Outcome::Ended]) => {}
            (step, outcome) => panic!("{step}: {outcome:?}"),
        }
        rig.assert_settled();
        // What cleans up asks for no session of its own.
        assert_eq!(rig.creates(), creates, "{step}");
    }
}

#[tokio::test]
async fn an_extend_killed_at_any_step_keeps_the_money_and_the_end_together() {
    for step in EXTEND {
        let rig = Rig::new();
        let id = rig.start("t4").await;
        killed_at(&rig, "extends", step);
        assert_nothing_lost(&rig);
        assert_eq!(rig.recover().await, [Outcome::Fine], "{step}");
        let server = rig.server(&id);
        assert!(server.proved_end <= Some(server.reserved_end), "{step}");
        rig.life().end(&id).await.expect("ended");
        rig.assert_settled();
    }
}

/// Only the hours of the later end are given back. The traffic that was announced stays set aside.
#[tokio::test]
async fn an_extend_killed_before_it_moved_the_end_keeps_the_announced_traffic() {
    let rig = Rig::new();
    let id = rig.start("t4").await;
    let traffic = Usd::from_micros(1_000_000);
    for mut record in rig.records() {
        match &mut record.body {
            Body::Server(server) => server.beside.traffic = Some(traffic),
            Body::Reservation(its) => {
                its.amount = its.amount.checked_add(traffic).expect("a small sum");
            }
            _ => continue,
        }
        rig.store.write(|write| write.put(&record)).expect("kept");
    }
    let before = rig.spent();
    killed_at(&rig, "extends", "extend.reserved");
    assert!(rig.spent() > before, "the hours are set aside");
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    assert_eq!(rig.spent(), before);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn an_end_killed_at_any_step_is_finished_by_the_next_command() {
    for step in END {
        let rig = Rig::new();
        rig.start("t4").await;
        rig.clock.pass(SignedDuration::from_mins(20));
        killed_at(&rig, "ends", step);
        assert_nothing_lost(&rig);
        let outcome = rig.recover().await;
        if ["end.closed", "end.key-deleted"].contains(&step) {
            assert_eq!(outcome, [], "{step}");
        } else {
            assert_eq!(outcome, [Outcome::Ended], "{step}");
        }
        rig.assert_settled();
    }
}

/// Google made the session, and nobody heard of it. It is found by its ID, and no second one is asked for.
#[tokio::test]
async fn the_answer_to_a_start_is_lost() {
    for fault in [Fault::Silent, Fault::Cut, Fault::Garbage("<html>")] {
        let rig = Rig::new();
        rig.google().fail("runtimes.create", fault.clone());
        let started = rig.try_start("t4").await;
        assert_nothing_lost(&rig);
        assert_eq!(rig.creates(), 1, "{fault:?}");
        match started {
            Ok(started) => {
                let id = started.record.id;
                rig.life().end(&id).await.map(drop).expect("ended");
            }
            Err(why) => {
                // Said to be so, and settled by the next command.
                let outcome = rig.recover().await;
                assert!(
                    matches!(outcome.as_slice(), [] | [Outcome::Ended]),
                    "{fault:?}: {why:?}: {outcome:?}"
                );
            }
        }
        rig.assert_settled();
        assert_eq!(rig.creates(), 1, "{fault:?}");
    }
}

/// The session shows up only after the program that asked for it has given up.
#[tokio::test]
async fn a_session_that_comes_late_is_still_found_and_ended() {
    let rig = Rig::new();
    rig.google().fail("runtimes.create", Fault::Silent);
    let late = SignedDuration::from_mins(40);
    rig.google().next_start(Start::After(late));
    let why = rig.try_start("t4").await.expect_err("nobody saw it");
    let open = |rig: &Rig| rig.records().iter().any(|record| record.is_open());
    assert!(open(&rig), "it may still come: {why:?}");
    // Meanwhile nothing else starts.
    rig.try_start("cpu").await.expect_err("one may still come");
    assert_eq!(rig.creates(), 1);
    rig.clock.pass(late);
    let outcome = rig.recover().await;
    assert_eq!(outcome, [Outcome::Ended], "{why:?}");
    rig.assert_settled();
}
