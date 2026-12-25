//! A start that is told to stop. What the real program does at each step is tested with the program.

use std::time::Duration;

use anyrig_base::child::Child;
use anyrig_lifecycle::{Lifecycle, Request, Stop};
use anyrig_types::cause::Cause;

use crate::{
    crashes::rig_of_the_parent,
    races::wait_for,
    rig::{Rig, request},
};

fn keyed() -> Request {
    Request {
        key: Some("one".to_owned()),
        ..request()
    }
}

/// The program that the parent holds at a step of its start.
#[test]
fn child_starts() {
    if let Some(rig) = rig_of_the_parent() {
        wait_for(rig.life().start(&keyed())).expect("a server");
    }
}

#[tokio::test]
async fn told_before_anything_was_written_it_starts_nothing() {
    let rig = Rig::new();
    let stop = Stop::default();
    assert!(stop.ask(), "the first time");
    assert!(!stop.ask(), "asked for already");
    let refusal = rig
        .life()
        .start_until(&request(), &stop)
        .await
        .expect_err("stopped");
    assert_eq!(refusal.cause, Cause::Stopped);
    assert_eq!(
        (stop.servers(), rig.records(), rig.fake.starts()),
        (&[][..], Vec::new(), 0)
    );
}

/// The server that another program is starting for the same key belongs to that program.
#[test]
fn told_while_it_waits_for_another_start_it_leaves_that_one_alone() {
    let rig = Rig::new();
    let folder = rig.folder().join("steps");
    std::fs::create_dir_all(&folder).expect("a folder");
    let vars = [("TEST_HOME", rig.home.root().as_os_str())];
    let first = Child::start("stops::child_starts", "start.pending", &folder, &vars);
    let stop = Stop::default();
    let patient = Lifecycle {
        patience: Duration::from_secs(600),
        ..rig.life()
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(150));
            stop.ask();
        });
        let refusal = wait_for(patient.start_until(&keyed(), &stop)).expect_err("stopped");
        assert_eq!(refusal.cause, Cause::Stopped);
    });
    assert_eq!(stop.servers(), []);
    assert!(first.go(), "the first start goes on to its end");
    let id = rig.only_server();
    assert_eq!(
        rig.server(&id).proved_end,
        Some(rig.server(&id).reserved_end)
    );
    wait_for(rig.life().end(&id)).expect("ended");
    rig.assert_settled();
}
