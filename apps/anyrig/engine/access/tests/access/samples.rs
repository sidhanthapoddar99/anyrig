//! What the server does while a command runs on it. The server is this computer, so its numbers are real ones.

use std::fs;

use anyrig_access::Ran;
use anyrig_base::stop::Asked;
use anyrig_types::{
    cause::Cause,
    record::{Body, Run},
    sample::{Sample, gaps},
};

use crate::{
    copies::until,
    rig::{Rig, SOON},
};

/// The one run here that has samples, with them.
fn kept(rig: &Rig) -> Option<(Run, Vec<Sample>)> {
    let mut runs = rig.runs().into_iter();
    runs.find_map(|(record, run)| {
        let samples = rig.store.samples(&record.id).expect("read");
        (!samples.is_empty()).then_some((run, samples))
    })
}

fn count(ran: &Ran) -> usize {
    let samples = ran.samples.as_ref().expect("asked for");
    assert_eq!(samples.problem, None);
    samples.count
}

/// How many programs take samples on the server with this home, which is that of one test alone.
fn at_work(home: &str) -> usize {
    let all = fs::read_dir("/proc").expect("read").flatten();
    let is_its = |one: &fs::DirEntry| {
        let environ = fs::read(one.path().join("environ")).unwrap_or_default();
        let environ = String::from_utf8_lossy(&environ);
        let has = |word: &str| environ.split('\0').any(|one| one == word);
        has(&format!("HOME={home}")) && has("ANYRIG_SAMPLER=1")
    };
    all.filter(is_its).count()
}

pub(crate) async fn home_there(rig: &Rig) -> String {
    rig.run(&["sh", "-c", "printf %s \"$HOME\""]).await.1
}

/// Waits until five samples are kept. A GPU that answers late has the ones before it written down on their own.
pub(crate) async fn has_kept(rig: &Rig) {
    until("five samples", || {
        kept(rig).is_some_and(|(_, samples)| samples.len() >= 5)
    })
    .await;
}

pub(crate) async fn goes_away(home: &str) {
    until("the end of what takes samples", || at_work(home) == 0).await;
}

/// Runs what keeps one core busy, and gives it with its samples.
async fn busy_for_three_seconds() -> (Ran, Run, Vec<Sample>) {
    let rig = Rig::new().await;
    let script = "echo out; echo err >&2; end=$(($(date +%s)+3)); \
                  while [ $(date +%s) -le $end ]; do :; done; exit 9";
    let (words, asked) = (["sh", "-c", script], Asked::default());
    let ran = rig.run_sampled(&words, &asked).await.expect("it ran");
    assert_eq!((ran.exit_code, ran.is_whole), (9, true));
    let read = |path| fs::read_to_string(path).expect("kept");
    assert_eq!(
        (read(&ran.stdout), read(&ran.stderr)),
        ("out\n".into(), "err\n".into())
    );
    let (run, samples) = kept(&rig).expect("some");
    (ran, run, samples)
}

#[tokio::test]
async fn a_command_that_works_shows_in_the_samples_and_goes_as_it_would_without_them() {
    // A computer that stands still in the very first second has no sample of it, and then it is done again.
    let mut tries = 5;
    let (ran, run, samples) = loop {
        let (ran, run, samples) = busy_for_three_seconds().await;
        tries -= 1;
        if tries == 0 || samples.first().is_some_and(|one| one.second == 1) {
            break (ran, run, samples);
        }
    };
    assert_eq!(samples.len(), count(&ran));
    let sampled = run.sampled.expect("said");
    assert_eq!(
        (sampled.step, samples.first().map(|one| one.second)),
        (1, Some(1))
    );
    // As many as there were seconds, however busy this computer is, unless it stood still.
    let seconds: u32 = samples.iter().map(|one| one.seen).sum();
    let lost: u32 = gaps(&samples, 1).iter().map(|(from, to)| to - from).sum();
    assert!(
        seconds >= 3 && seconds + lost == samples.last().expect("one").second,
        "{samples:?}"
    );
    let cores = std::thread::available_parallelism().expect("known").get();
    let at_least = 1000 / u32::try_from(cores).expect("few") / 2;
    assert!(samples.iter().any(|one| one.cpu >= at_least), "{samples:?}");
    assert!(
        samples
            .iter()
            .all(|one| one.cpu <= 1000 && one.memory < sampled.memory)
    );
    let begun = sampled.from.duration_since(ran.record.created_at);
    assert!(begun.as_secs().abs() <= 60, "{begun}");
}

#[tokio::test]
async fn a_short_command_does_not_wait_for_its_samples() {
    let rig = Rig::new().await;
    let ran = rig.run_sampled(&["true"], &Asked::default()).await;
    let ran = ran.expect("it ran");
    let samples = ran.samples.expect("asked for");
    // A computer that is very busy may take long enough for one.
    assert_eq!(samples.count == 0, samples.problem.is_some(), "{samples:?}");
    let ran = rig.try_run(&["true"]).await.expect("it ran");
    assert_eq!(ran.samples, None);
    let Body::Run(run) = ran.record.body else {
        panic!("no run");
    };
    assert_eq!(run.sampled, None);
}

#[tokio::test]
async fn what_takes_the_samples_is_not_left_when_a_command_is_stopped() {
    let rig = Rig::new().await;
    let (home, asked) = (home_there(&rig).await, Asked::default());
    let stop = async {
        has_kept(&rig).await;
        // For a moment between two readings there is none.
        until("what takes samples", || at_work(&home) > 0).await;
        asked.ask();
    };
    let words = ["sleep", "100"];
    let (ran, ()) = tokio::join!(rig.run_sampled(&words, &asked), stop);
    let refusal = ran.expect_err("it was stopped");
    assert_eq!(refusal.cause, Cause::Stopped);
    // Nothing of the command is left, and what took the samples was not taken for it.
    assert!(
        refusal.message.contains("was ended, with everything"),
        "{refusal:?}"
    );
    let (run, samples) = kept(&rig).expect("some");
    assert!(run.sampled.is_some() && samples.len() >= 5, "{samples:?}");
    goes_away(&home).await;
}

#[tokio::test]
async fn a_broken_connection_ends_the_samples_where_the_last_one_was_seen() {
    let mut rig = Rig::new().await;
    // Nobody mends it.
    rig.limits.lost = SOON;
    let home = home_there(&rig).await;
    let cut = async {
        has_kept(&rig).await;
        rig.doors.cut();
    };
    let (words, asked) = (["sleep", "100"], Asked::default());
    let (ran, ()) = tokio::join!(rig.run_sampled(&words, &asked), cut);
    assert_eq!(ran.expect_err("it broke").cause, Cause::ConnectionLost);
    let (run, samples) = kept(&rig).expect("some");
    Rig::assert_nobody_saw_its_end(&run);
    // Each one that is kept was seen, up to the last one that came.
    let seen: u32 = samples.iter().map(|one| one.seen).sum();
    let lost: u32 = gaps(&samples, 1).iter().map(|(from, to)| to - from).sum();
    let last = samples.last().expect("some").second;
    assert!(samples.len() >= 5 && seen + lost == last, "{samples:?}");
    // Without ssh the command itself goes on there, and what takes the samples goes with it.
    if !crate::IS_LINKED {
        goes_away(&home).await;
    }
}
