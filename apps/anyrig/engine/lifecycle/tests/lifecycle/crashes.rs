//! anyrig is killed at every marked step, and two programs meet at every order that matters. The test
//! program starts itself again as the program that dies.

use std::{env, path::PathBuf};

use anyrig_base::child::{self, Child};
use anyrig_lifecycle::Outcome;
use anyrig_types::{cause::Cause, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

const START: [&str; 13] = [
    "start.recorded",
    "start.proof-written",
    "start.keys-made",
    "start.asked",
    "start.id-written",
    "start.pending",
    "host-key.made",
    "host-key.known",
    "host-key.used",
    "host-key.seen",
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

pub(crate) fn rig_of_the_parent() -> Option<Rig> {
    child::is_child().then(|| Rig::at(&PathBuf::from(env::var_os("TEST_HOME").expect("a home"))))
}

#[tokio::test]
async fn child_starts() {
    if let Some(rig) = rig_of_the_parent() {
        rig.life().start(&request()).await.expect("started");
    }
}

#[tokio::test]
async fn child_extends() {
    if let Some(rig) = rig_of_the_parent() {
        rig.life()
            .extend(&rig.only_server(), rig.end_time(HOURS + 2))
            .await
            .expect("extended");
    }
}

#[tokio::test]
async fn child_ends() {
    if let Some(rig) = rig_of_the_parent() {
        rig.life().end(&rig.only_server()).await.expect("ended");
    }
}

/// A program doing `what`, waiting at `step`.
pub(crate) fn at(rig: &Rig, what: &str, step: &str) -> Child {
    Child::start(
        &format!("crashes::child_{what}"),
        step,
        rig.folder(),
        &[("TEST_HOME", rig.home.root().as_os_str())],
    )
}

#[tokio::test]
async fn a_start_killed_at_any_step_leaves_nothing_behind() {
    for step in START {
        let rig = Rig::new();
        at(&rig, "starts", step).kill();
        rig.assert_nothing_lost();
        let id = rig.only_server();
        match (step, rig.recover().await.as_slice()) {
            // Nobody can tell yet whether the provider was asked, so the money stays reserved.
            (
                "start.recorded" | "start.proof-written" | "start.keys-made",
                [Outcome::Unsettled(refusal)],
            ) => {
                assert_eq!(refusal.cause, Cause::CannotTell);
                rig.fake
                    .pass_time(SignedDuration::from_hours(HOURS) + SignedDuration::from_mins(1));
                assert_eq!(rig.recover().await, [Outcome::Ended]);
            }
            ("start.proved", [Outcome::Fine]) => {
                rig.life().end(&id).await.map(drop).expect("ended")
            }
            (
                "start.asked" | "start.id-written" | "start.pending" | "host-key.made"
                | "host-key.known" | "host-key.used" | "host-key.seen" | "start.answered",
                [Outcome::Ended],
            ) => {}
            // Its proof had passed and only the record did not say so.
            ("start.marked", [Outcome::Ended]) => {}
            (step, outcome) => panic!("{step}: {outcome:?}"),
        }
        rig.assert_settled();
    }
}

#[tokio::test]
async fn an_extend_killed_at_any_step_keeps_the_money_and_the_end_together() {
    for step in EXTEND {
        let rig = Rig::new();
        let id = rig.start(&request()).await;
        at(&rig, "extends", step).kill();
        rig.assert_nothing_lost();
        assert_eq!(rig.recover().await, [Outcome::Fine], "{step}");
        let real = rig.fake.left()[0].end;
        assert_eq!(
            rig.server(&id).proved_end,
            real,
            "{step}: the record says what the server holds"
        );
        // Nobody comes back. It ends itself, and the records hold at least what it cost.
        rig.fake.pass_time(SignedDuration::from_hours(HOURS + 5));
        assert_eq!(rig.recover().await, [Outcome::HadEnded], "{step}");
        rig.assert_settled();
    }
}

#[tokio::test]
async fn an_end_killed_at_any_step_is_finished_by_the_next_command() {
    for step in END {
        let rig = Rig::new();
        let id = rig.start(&request()).await;
        rig.fake.pass_time(SignedDuration::from_hours(1));
        at(&rig, "ends", step).kill();
        rig.assert_nothing_lost();
        // Nobody may lose the key of a server that may still run.
        let has_key = rig.home.keys(&id).join("key").exists();
        assert_eq!(has_key, step != "end.key-deleted", "{step}");
        if ["end.closed", "end.key-deleted"].contains(&step) {
            // The server is gone, and the proof still brings the next command back for the rest.
            assert_eq!(rig.server(&id).state, ServerState::Gone);
            assert!(rig.home.proof(&id).exists());
            assert_eq!(rig.recover().await, []);
        } else {
            assert_eq!(rig.server(&id).state, ServerState::Ending, "{step}");
            assert_eq!(rig.recover().await, [Outcome::Ended], "{step}");
        }
        rig.assert_settled();
    }
}

#[tokio::test]
async fn recovery_never_touches_a_start_that_is_still_at_work() {
    for step in START {
        let rig = Rig::new();
        let start = at(&rig, "starts", step);
        assert_eq!(rig.recover().await, [Outcome::Busy], "{step}");
        assert_eq!(
            rig.life()
                .end(&rig.only_server())
                .await
                .expect_err("at work")
                .cause,
            Cause::Busy,
            "{step}"
        );
        assert!(start.go(), "{step}: the start finishes");
        let id = rig.only_server();
        assert_eq!(rig.server(&id).state, ServerState::Proved);
        rig.life().end(&id).await.expect("ended");
        rig.assert_settled();
    }
}

#[tokio::test]
async fn an_extend_and_an_end_never_cross() {
    for (first, step) in [
        ("extends", "extend.reserved"),
        ("extends", "extend.moved"),
        ("ends", "end.recorded"),
    ] {
        let rig = Rig::new();
        let id = rig.start(&request()).await;
        let first = at(&rig, first, step);
        assert_eq!(
            rig.life().end(&id).await.expect_err("at work").cause,
            Cause::Busy,
            "{step}"
        );
        let refusal = rig
            .life()
            .extend(&id, rig.end_time(HOURS + 4))
            .await
            .expect_err("at work");
        assert_eq!(refusal.cause, Cause::Busy, "{step}");
        assert!(first.go(), "{step}");
        rig.life().end(&id).await.expect("ended");
        rig.assert_settled();
    }
}
