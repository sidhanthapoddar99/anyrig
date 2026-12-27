//! Ending a command on the server, with everything that it started.

use std::{
    fs,
    time::{Duration, Instant},
};

use anyrig_access::{Ends, Ran};
use anyrig_base::stop::Asked;
use anyrig_fake::Trouble;
use anyrig_types::cause::{Cause, Refusal};
#[cfg(target_os = "linux")]
use anyrig_types::id::RecordId;

use crate::{
    copies::until,
    rig::{Heard, Rig, SOON},
};

/// Runs the script, and does `then` once it has said that it is up.
async fn run_until_up(
    rig: &Rig,
    script: &str,
    asked: &Asked,
    then: impl AsyncFnOnce(),
) -> Result<Ran, Refusal> {
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let told = async {
        out.hears("up\n").await;
        then().await;
    };
    let words = ["sh", "-c", script];
    tokio::join!(rig.run_with(&words, None, ends, asked), told).0
}

/// How many programs on this computer, which is the server, belong to the run. Only Linux says it.
#[cfg(target_os = "linux")]
pub(crate) fn left(run: &RecordId) -> usize {
    let mark = format!("ANYRIG_RUN={run}");
    let all = fs::read_dir("/proc").expect("Linux").flatten();
    let has = |one: &fs::DirEntry| {
        let its = fs::read(one.path().join("environ")).unwrap_or_default();
        its.split(|byte| *byte == 0)
            .any(|word| word == mark.as_bytes())
    };
    all.filter(has).count()
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_command_ends_with_everything_it_started() {
    let rig = Rig::new().await;
    // One that ends at the first word, one that waits for the second, and one that has left the session and
    // listens to neither.
    let script = "
        sleep 100 &
        sh -c 'trap \"\" INT; sleep 101; sleep 102' &
        setsid sh -c 'trap \"\" INT TERM; sleep 103; sleep 104; sleep 105' &
        trap '' INT
        echo up
        while true; do wait; sleep 1; done";
    let asked = Asked::default();
    let ran = run_until_up(&rig, script, &asked, async || {
        // The script, the three that it starts, and what two of these wait with once they have said what they do not
        // listen to.
        let run = rig.runs()[0].0.id.clone();
        until("all of them", || left(&run) >= 6).await;
        asked.ask();
    });
    let refusal = ran.await.expect_err("stopped");
    assert_eq!(refusal.cause, Cause::Stopped);
    assert!(
        refusal.message.contains("with everything it had started"),
        "{refusal:?}"
    );
    let (record, run) = rig.runs().remove(0);
    assert_eq!(left(&record.id), 0);
    assert!(run.ended_at.is_some());
}

#[tokio::test]
async fn a_command_gets_the_time_to_say_its_last_words() {
    let mut rig = Rig::new().await;
    rig.limits.stop = Duration::from_secs(30);
    let script = "trap 'sleep 0.1; echo bye; exit 4' INT; echo up; while true; do sleep 0.05; done";
    let asked = Asked::default();
    let ran = run_until_up(&rig, script, &asked, async || {
        asked.ask();
    });
    assert_eq!(ran.await.expect_err("stopped").cause, Cause::Stopped);
    let (record, run) = rig.runs().remove(0);
    // An own server that is a Mac cannot say that nothing is left, so such a run stays open and has no code.
    let is_known = cfg!(target_os = "linux") || !crate::IS_OWN;
    assert_eq!(run.exit_code, is_known.then_some(4));
    let kept = fs::read_to_string(rig.home.stdout(&record.id));
    assert_eq!(kept.expect("kept"), "up\nbye\n");
}

#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux can end what still runs on the played server"
)]
async fn the_second_word_gives_up_at_once_and_says_what_may_run() {
    let rig = Rig::new().await;
    let asked = Asked::default();
    let mut told = Instant::now();
    let ran = run_until_up(&rig, "echo up; sleep 100", &asked, async || {
        // Nobody on the server can hear the first one.
        rig.doors.freeze();
        asked.ask();
        tokio::time::sleep(Duration::from_millis(100)).await;
        told = Instant::now();
        asked.ask();
    });
    let refusal = ran.await.expect_err("stopped");
    // The first word alone would wait for longer than for one connection.
    assert!(told.elapsed() < rig.limits.connect);
    assert_eq!(refusal.cause, Cause::Stopped);
    assert!(refusal.message.contains("may still run on demo"));
    assert_eq!(rig.runs()[0].1.exit_code, None);
}

#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "only Linux can end what still runs on the played server"
)]
async fn a_server_that_does_not_answer_is_not_said_to_have_ended_it() {
    let mut rig = Rig::new().await;
    // Its connection stands before the limits get short, and is the only one that the command needs.
    rig.run(&["true"]).await;
    rig.limits.stop = Duration::ZERO;
    rig.limits.looks = Duration::ZERO;
    rig.limits.connect = SOON;
    // Over a link each call is one of its own, also the first one.
    rig.limits.question = Duration::from_secs(10);
    let asked = Asked::default();
    let ran = run_until_up(&rig, "echo up; sleep 100", &asked, async || {
        rig.doors.freeze();
        asked.ask();
    });
    let refusal = ran.await.expect_err("stopped");
    assert_eq!(refusal.cause, Cause::Stopped);
    assert!(refusal.message.contains("may still run on demo"));
}

#[tokio::test]
async fn told_before_it_began_nothing_runs() {
    let rig = Rig::with(Some(Trouble::Silent)).await;
    let asked = Asked::default();
    let ran = rig.run_with(&["true"], None, Ends::default(), &asked);
    let told = async {
        until("a connection", || rig.doors.taken() > 0).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        asked.ask();
    };
    let (ran, ()) = tokio::join!(ran, told);
    let refusal = ran.expect_err("stopped");
    assert_eq!(refusal.cause, Cause::Stopped);
    assert!(refusal.message.contains("nothing ran"));
    assert_eq!(rig.runs(), []);
}
