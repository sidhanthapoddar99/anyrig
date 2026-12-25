//! `anyrig run`, `--sample`, groups and the background service, with sessions at Google Colab.

use anyrig_base::clock::Clock;
use rustix::process::Signal;

use super::*;
use crate::{
    computer::{Paused, watched},
    stopped::{signal, stopped_code},
};

const JOB: &str = "mkdir out; cp in out/it; sleep 2.2; echo said; exit 3";

impl Lab {
    /// With a folder to push.
    fn with_files() -> Self {
        let lab = Self::new();
        fs::create_dir(lab.computer.work().join("src")).expect("made");
        fs::write(lab.computer.work().join("src/in"), "it").expect("written");
        lab
    }

    /// Whether nothing of this job is left, here and at Google.
    fn is_over(&self, what: &str) {
        assert_eq!(self.google.sessions(), [] as [String; 0], "{what}");
        assert_eq!(self.computer.result(&["ps"])["open_servers"], 0, "{what}");
        assert_eq!(self.google.count("runtimes.create"), 1, "{what}");
    }

    /// Waits for the look of the service that comes after the time that it has let pass.
    fn looks_again(&self) {
        let last = || self.computer.result(&["service"])["work"][0]["last"].take();
        let before = wait("a first look", || {
            Some(last()).filter(|last| !last.is_null())
        });
        self.clock.pass(SignedDuration::from_mins(6));
        wait("the next look", || (last() != before).then_some(()));
    }
}

fn job(script: &str) -> [&str; 18] {
    [
        "run", "--type", "t4", "--for", "2h", "--name", "demo", "--yes", "--sample", "--push",
        "src", "--pull", "out", "--", "sh", "-c", script, "x",
    ]
}

fn hears_it_stop(paused: &mut Paused) {
    use std::io::{BufRead, BufReader};
    let mut lines = BufReader::new(paused.process.stderr.as_mut().expect("piped")).lines();
    let found = lines.any(|line| line.expect("text").contains("The server is ended"));
    assert!(found, "it never said that it stops");
}

#[test]
fn a_group_is_refused_before_anybody_agrees() {
    let lab = Lab::new();
    let its = &lab.computer;
    let up = ["up", "--type", "t4", "--for", "2h", "--count", "2"];
    let alone = [&up[..], &["--at-least", "1"]].concat();
    for words in [&up[..], &alone] {
        its.refused(&[words, &["--yes"]].concat(), Cause::QuotaFull);
        its.refused(&[words, &["--dry-run"]].concat(), Cause::QuotaFull);
        let mut asked = lab.at_a_terminal(words);
        let code = asked.ended().code();
        assert_eq!(code, Some(i32::from(Cause::QuotaFull.exit_code())));
        let said = asked.text();
        assert!(!said.contains("Type y"), "{said}");
    }
    let history = its.result(&["history"]);
    assert_eq!(history["servers"], json!([]), "no money was set aside");
    assert_eq!(lab.google.count("runtimes.create"), 0);
}

#[test]
fn a_job_brings_everything_back_and_its_session_ends() {
    let lab = Lab::with_files();
    let its = &lab.computer;
    let output = its.run(&job(JOB));
    let err = text(&output.stderr);
    assert_eq!(
        (output.status.code(), text(&output.stdout)),
        (Some(3), "said\n"),
        "{err}"
    );
    assert_eq!(
        fs::read_to_string(its.work().join("out/it")).expect("pulled"),
        "it"
    );
    lab.is_over("done");
    let all = its.result(&["samples"]);
    assert!(
        all["samples"].as_array().is_some_and(|its| its.len() >= 2),
        "{all}"
    );
}

#[test]
fn ctrl_c_in_a_job_ends_its_session() {
    for step in ["start.pending", "push.sending", "run.started", "job.ran"] {
        let lab = Lab::with_files();
        let mut paused = lab.computer.until(step, &job(JOB));
        signal(&paused, Signal::INT);
        hears_it_stop(&mut paused);
        let output = paused.finish();
        let err = text(&output.stderr);
        assert_eq!(output.status.code(), stopped_code(), "{step}: {err}");
        assert!(!lab.computer.work().join("out").exists(), "{step}");
        lab.is_over(step);
    }
}

/// The next start ends it, and then finds the one place free.
#[test]
fn the_session_of_a_job_that_was_killed_is_ended_before_the_next_start() {
    for step in ["start.pending", "run.started", "job.pulled", "end.recorded"] {
        let lab = Lab::with_files();
        // Dropping it kills it.
        drop(lab.computer.until(step, &job(JOB)));
        let id = lab.computer.result(&["ps"])["servers"][0]["id"].take();
        let next = lab.up();
        assert_eq!(next["settled"][0]["id"], id, "{step}: {next}");
        assert_eq!(next["settled"][0]["problem"], Value::Null, "{step}");
        assert_eq!(lab.google.sessions().len(), 1, "{step}");
        lab.computer.result(&["down", "demo", "--yes"]);
    }
}

#[test]
fn the_session_of_a_job_that_was_killed_goes_while_nobody_is_there() {
    for step in ["job.started", "run.started", "job.pulled"] {
        let lab = watched(Lab::with_files);
        let paused = lab.computer.until(step, &job(JOB));
        lab.looks_again();
        assert_eq!(lab.google.sessions().len(), 1, "{step}: it is at work");
        drop(paused);
        wait(step, || lab.google.sessions().is_empty().then_some(()));
        wait("its record", || {
            (lab.computer.result(&["ps"])["open_servers"] == 0).then_some(())
        });
        lab.is_over(step);
    }
}

/// Colab gives an idle session back sooner than a used one. A look that touched it would keep it.
#[test]
fn the_service_asks_google_and_never_an_idle_session() {
    let lab = watched(Lab::new);
    lab.up();
    // The first look may come with the start itself.
    lab.looks_again();
    let before = lab.google.asked().len();
    for _ in 0..3 {
        lab.looks_again();
    }
    let asked = lab.google.asked().split_off(before);
    assert!(
        asked.iter().any(|one| one.starts_with("runtimes.")),
        "{asked:?}"
    );
    let not_google = |one: &&String| {
        ![
            "runtimes.",
            "operations.",
            "gcloud",
            "colab",
            "tokeninfo",
            "userinfo",
        ]
        .iter()
        .any(|its| one.starts_with(its))
    };
    assert_eq!(asked.iter().find(not_google), None, "{asked:?}");
    assert_eq!(lab.google.count("runtimes.create"), 1);
    lab.computer.result(&["down", "demo", "--yes"]);
}

/// First the session ends itself, and then the service only closes its record. When the program in it is gone, the
/// service ends the session.
#[test]
fn a_session_past_its_end_is_closed_while_nobody_is_there() {
    for is_broken in [false, true] {
        let lab = watched(Lab::new);
        let end = lab.up()["proved_end"].take();
        let end: jiff::Timestamp = end.as_str().expect("an end").parse().expect("a time");
        if is_broken {
            lab.google.kill_programs(&lab.google.sessions()[0]);
        }
        let late = SignedDuration::from_mins(if is_broken { 11 } else { 2 });
        lab.clock.pass(end.duration_since(lab.clock.now()) + late);
        wait("its end", || {
            (lab.computer.result(&["ps"])["open_servers"] == 0).then_some(())
        });
        lab.is_over("past its end");
        let its = lab.computer.result(&["history"])["servers"][0].take();
        assert_eq!(its["is_end_unknown"], !is_broken, "{its}");
    }
}
