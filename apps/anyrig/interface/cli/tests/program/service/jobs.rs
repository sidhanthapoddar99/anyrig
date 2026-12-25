//! A job and the service beside it. A job that is at work keeps its server however often the service looks, and one
//! whose program died loses it soon, though nothing was written down about that.

use super::*;
use crate::{
    computer::watched,
    jobs::{STEPS, computer as with_files, job},
};

/// Lets so much time pass that the service looks again, and waits until it has.
fn looks_again(computer: &Computer) {
    let last = || computer.result(&["service"])["work"][0]["last"].take();
    let before = wait("a first look", || {
        Some(last()).filter(|last| !last.is_null())
    });
    computer.cloud().pass_time(SignedDuration::from_mins(6));
    wait("the next look", || (last() != before).then_some(()));
}

#[test]
fn a_job_at_work_keeps_its_server_however_often_the_service_looks() {
    for step in [
        "job.started",
        "push.sending",
        "run.started",
        "job.ran",
        "job.pulled",
        "job.ending",
    ] {
        let computer = watched(with_files);
        let paused = computer.until(step, &job("mkdir out; echo x >out/y"));
        for _ in 0..2 {
            looks_again(&computer);
            assert_eq!(computer.cloud().left().len(), 1, "{step}");
        }
        let output = paused.finish();
        assert!(output.status.success(), "{step}: {}", text(&output.stderr));
        assert_eq!(computer.cloud().left(), [], "{step}");
    }
}

#[test]
fn a_job_that_is_killed_loses_its_server_while_nobody_is_there() {
    for step in STEPS {
        let computer = watched(with_files);
        let paused = computer.until(step, &job("mkdir out; echo x >out/y"));
        // The service knows the server by then, and knows it as one that stands well.
        looks_again(&computer);
        // Dropping it kills it.
        drop(paused);
        is_all_gone(&computer, step);
    }
}

#[test]
fn a_server_that_a_job_keeps_is_nothing_to_clean_up() {
    let computer = watched(with_files);
    let words = ["run", "--type", "t3.small", "--yes", "--keep", "--", "true"];
    let output = computer.run(&words);
    assert!(output.status.success(), "{}", text(&output.stderr));
    looks_again(&computer);
    looks_again(&computer);
    assert_eq!(computer.cloud().left().len(), 1);
}
