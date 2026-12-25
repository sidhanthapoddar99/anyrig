//! Commands that nobody follows any more, and the limit that ends one without anybody. Nothing else on the server may
//! ever be ended with them.

use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use anyrig_access::{Ends, Remains, Wanted, leave_run};
use anyrig_base::{clock::Clock, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::Process,
    record::{Body, EndedBy, Record, Run},
};
use jiff::SignedDuration;

use crate::rig::{Heard, Rig};

/// A program of somebody else on the server, with one that it started. It leads a session of its own.
struct Stranger(Child);

impl Stranger {
    fn new() -> Self {
        let mut command = Command::new("setsid");
        command.args(["sh", "-c", "sleep 300 & echo up; wait"]);
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut its = Self(command.spawn().expect("setsid starts"));
        let mut up = [0; 3];
        let out = its.0.stdout.as_mut().expect("piped");
        std::io::Read::read_exact(out, &mut up).expect("it is up");
        its
    }

    fn number(&self) -> u32 {
        self.0.id()
    }

    /// How many of its two programs still run.
    fn count(&self) -> usize {
        let session = self.number().to_string();
        let said = Command::new("ps")
            .args(["-o", "pid=", "-s", &session])
            .output();
        let said = String::from_utf8(said.expect("ps starts").stdout).expect("text");
        said.lines().count()
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let group = format!("-{}", self.number());
        let _ = Command::new("kill").args(["-KILL", "--", &group]).status();
        let _ = self.0.wait();
    }
}

impl Rig {
    /// Runs it with a limit until it says `up`, and then the connection breaks.
    pub(crate) async fn lose(&self, script: &str, limit: Option<Duration>) -> RecordId {
        let out = Heard::default();
        let ends = Ends {
            out: out.end(),
            ..Ends::default()
        };
        let command = ["sh", "-c", script].map(Into::into);
        let wanted = Wanted {
            command: &command,
            folder: None,
            samples: false,
            limit,
        };
        let (asked, host) = (Asked::default(), self.host());
        let before = host.open_runs().expect("read");
        let (ran, ()) = tokio::join!(host.run(&wanted, ends, &asked), async {
            out.hears("up\n").await;
            self.doors.cut();
        });
        assert_eq!(ran.expect_err("lost").cause, Cause::ConnectionLost);
        let mut open = host.open_runs().expect("read").into_iter();
        let new = open.find(|run| before.iter().all(|other| other.id != run.id));
        new.expect("it stays open").id
    }

    pub(crate) fn run_called(&self, id: &RecordId) -> (Record, Run) {
        let mut runs = self.runs().into_iter();
        runs.find(|(record, _)| record.id == *id).expect("kept")
    }

    fn change_run(&self, id: &RecordId, change: impl FnOnce(&mut Run)) {
        let (mut record, _) = self.run_called(id);
        if let Body::Run(run) = &mut record.body {
            change(run);
        }
        self.store
            .write(|write| write.put(&record))
            .expect("written");
    }
}

/// How many programs there carry the name of this run.
fn left(run: &RecordId) -> usize {
    numbers(run).len()
}

fn numbers(run: &RecordId) -> Vec<String> {
    let mark = format!("ANYRIG_RUN={run}");
    let all = std::fs::read_dir("/proc").expect("Linux").flatten();
    all.filter(|one| {
        let its = std::fs::read(one.path().join("environ")).unwrap_or_default();
        its.split(|byte| *byte == 0)
            .any(|word| word == mark.as_bytes())
    })
    .map(|one| one.file_name().to_string_lossy().into_owned())
    .collect()
}

async fn until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// One in its session and one that has left it.
const TWO: &str = "sleep 300 & setsid sleep 300 & sleep 0.2; echo up; sleep 300";

#[tokio::test]
async fn a_lost_command_is_ended_with_all_that_it_started() {
    let rig = Rig::new().await;
    let stranger = Stranger::new();
    let other = rig.lose(TWO, None).await;
    let run = rig.lose(TWO, None).await;
    let (_, its) = rig.run_called(&run);
    Rig::assert_nobody_saw_its_end(&its);
    let host = rig.host();
    let looked = host.look_at_run(&run).await.expect("asked");
    assert!(matches!(looked.remains, Remains::These(_)), "{looked:?}");
    assert!(looked.record.is_open() && left(&run) >= 3);

    let stopped = host.stop_run(&run).await.expect("asked");
    assert_eq!(stopped.remains, Remains::Nothing);
    let (record, its) = rig.run_called(&run);
    assert_eq!(
        (record.is_open(), its.ended_by),
        (false, Some(EndedBy::Stop))
    );
    assert_eq!(left(&run), 0);
    // The other command and the stranger's programs have nothing to do with it.
    assert!(left(&other) >= 3 && rig.run_called(&other).0.is_open());
    assert_eq!(stranger.count(), 2);
    let again = host.stop_run(&run).await.expect_err("it has ended");
    assert_eq!(again.cause, Cause::NotFound);
}

/// The command is gone, and its number belongs to a program of somebody else by now.
#[tokio::test]
async fn a_number_that_was_given_out_anew_is_left_alone() {
    let rig = Rig::new().await;
    let stranger = Stranger::new();
    let run = rig.lose(TWO, None).await;
    let (_, its) = rig.run_called(&run);
    let process = its.process.expect("known");
    rig.change_run(&run, |run| {
        run.process = Some(Process {
            number: stranger.number(),
            born: process.born.clone(),
        });
    });
    // What carries the name of the run is still found, whoever has the number.
    let stopped = rig.host().stop_run(&run).await.expect("asked");
    assert_eq!((left(&run), stranger.count()), (0, 2), "{stopped:?}");
    assert_eq!(stopped.remains, Remains::Nothing, "the rest is known too");

    // Without anything of it left nothing is ended at all.
    let run = rig.lose(TWO, None).await;
    let killed = Command::new("kill")
        .arg("-KILL")
        .args(numbers(&run))
        .status();
    assert!(killed.expect("kill starts").success());
    until("its end", || left(&run) == 0).await;
    rig.change_run(&run, |run| {
        run.process = Some(Process {
            number: stranger.number(),
            born: process.born.clone(),
        });
    });
    let stopped = rig.host().stop_run(&run).await.expect("asked");
    assert_eq!((stopped.remains, stranger.count()), (Remains::Nothing, 2));
    assert_eq!(rig.run_called(&run).1.ended_by, Some(EndedBy::NotSeen));
}

/// With the number of another boot nothing is ended, and the run closes with that reason.
#[tokio::test]
async fn a_server_that_started_again_closes_its_runs() {
    let rig = Rig::new().await;
    let stranger = Stranger::new();
    let run = rig.lose(TWO, None).await;
    rig.doors.restart(0);
    rig.change_run(&run, |run| {
        let process = run.process.as_mut().expect("known");
        process.number = stranger.number();
    });
    let stopped = rig.host().stop_run(&run).await.expect("asked");
    assert_eq!((stopped.remains, stranger.count()), (Remains::Restarted, 2));
    let (record, its) = rig.run_called(&run);
    assert_eq!(its.ended_by, Some(EndedBy::Restart));
    assert!(!record.is_open() && its.exit_code.is_none());
}

/// Nobody follows it: the connection broke, and this computer's clock is an hour behind by now.
#[tokio::test]
async fn a_limit_ends_a_command_that_nobody_follows() {
    let rig = Rig::new().await;
    let stranger = Stranger::new();
    let from = Instant::now();
    let run = rig.lose(TWO, Some(Duration::from_secs(2))).await;
    rig.fake.pass_time(SignedDuration::from_hours(1));
    assert!(left(&run) >= 3);
    until("its end", || left(&run) == 0).await;
    assert!(
        from.elapsed() >= Duration::from_secs(1),
        "not before its limit"
    );
    // The watcher goes too.
    until("the end of the rest", || rig.doors.commands().is_empty()).await;
    let looked = rig.host().look_at_run(&run).await.expect("asked");
    assert_eq!((looked.remains, stranger.count()), (Remains::Nothing, 2));
    // It says that nobody saw the end, although a limit was set, because nobody knows which of the two it was.
    let (_, its) = rig.run_called(&run);
    assert_eq!(its.ended_by, Some(EndedBy::NotSeen));
    assert!(its.ends_at.is_some());
}

async fn with_a_limit(rig: &Rig, script: &str, samples: bool) -> Result<u8, Refusal> {
    let command = ["sh", "-c", script].map(Into::into);
    let wanted = Wanted {
        command: &command,
        folder: None,
        samples,
        limit: Some(Duration::from_secs(2)),
    };
    let ran = rig
        .host()
        .run(&wanted, Ends::default(), &Asked::default())
        .await;
    ran.map(|ran| ran.exit_code)
}

#[tokio::test]
async fn a_limit_that_somebody_follows_is_told_as_one() {
    let rig = Rig::new().await;
    for samples in [false, true] {
        let refusal = with_a_limit(&rig, TWO, samples).await.expect_err("late");
        assert_eq!(refusal.cause, Cause::Stopped);
        assert!(refusal.message.contains("reached its limit"), "{refusal:?}");
        assert!(
            refusal.message.contains("the server ended it"),
            "{refusal:?}"
        );
        let mut all = rig.runs();
        all.sort_by(|a, b| a.0.id.as_str().cmp(b.0.id.as_str()));
        let (record, run) = all.pop().expect("one");
        assert_eq!(run.ended_by, Some(EndedBy::Limit), "{run:?}");
        assert_eq!((record.is_open(), left(&record.id)), (false, 0));
    }
    until("the end of the rest", || rig.doors.commands().is_empty()).await;
}

#[tokio::test]
async fn a_command_that_ends_before_its_limit_leaves_no_watcher() {
    let rig = Rig::new().await;
    for samples in [false, true] {
        assert_eq!(with_a_limit(&rig, "exit 7", samples).await, Ok(7));
    }
    until("the end of the rest", || rig.doors.commands().is_empty()).await;
}

/// One that starts another in the background and ends itself has not ended: what it started still counts.
#[tokio::test]
async fn a_limit_reaches_what_a_command_left_behind() {
    let rig = Rig::new().await;
    let script = "setsid sleep 300 >/dev/null 2>&1 </dev/null & sleep 0.2; exit 0";
    assert_eq!(with_a_limit(&rig, script, false).await, Ok(0));
    let run = rig.runs().remove(0).0.id;
    assert_eq!(left(&run), 1);
    until("its end", || left(&run) == 0).await;
}

/// Where nobody can stop it, a person closes it, and no end and no cost is made up.
#[tokio::test]
async fn a_run_is_closed_by_hand_without_an_end() {
    let rig = Rig::new().await;
    let run = rig.lose(TWO, None).await;
    let host = rig.host();
    rig.change_run(&run, |run| run.process = None);
    let refusal = host.stop_run(&run).await.expect_err("nobody knows which");
    assert_eq!(refusal.cause, Cause::CannotTell);
    assert!(left(&run) >= 3 && rig.run_called(&run).0.is_open());
    let now = rig.fake.now();
    let closed = leave_run(&rig.home, &rig.store, &rig.node, &run, now).expect("closed");
    let Body::Run(its) = closed.body else {
        panic!("a run");
    };
    assert_eq!(
        (its.ended_by, its.exit_code),
        (Some(EndedBy::NotSeen), None)
    );
    assert!(left(&run) >= 3, "it ends nothing");
}
