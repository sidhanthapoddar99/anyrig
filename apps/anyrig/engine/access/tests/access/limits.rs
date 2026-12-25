//! The limit of a command, which the server holds by its own clock. It is the same on every kind of server.

use std::{fs, time::Duration};

use anyrig_access::{Ends, Wanted};
use anyrig_base::stop::Asked;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::EndedBy,
};

use crate::{
    copies::until,
    rig::{Rig, ServerClock},
    stops::left,
};

/// One in its session and one that has left it.
pub(crate) const TWO: &str = "sleep 300 & setsid sleep 300 & sleep 0.2; echo up; sleep 300";

/// For a command that has to run until the test puts the clock of its server forward by as much.
pub(crate) const LONG: Duration = Duration::from_hours(1);

/// Whether what ends this run after its limit is still there.
fn is_watched(run: &RecordId) -> bool {
    let all = fs::read_dir("/proc").expect("Linux").flatten();
    let mut words = all.map(|one| fs::read(one.path().join("cmdline")).unwrap_or_default());
    words.any(|words| {
        let words = String::from_utf8_lossy(&words);
        words.contains("anyrig-limit") && words.contains(run.as_str())
    })
}

async fn with_a_limit(
    rig: &Rig,
    script: &str,
    samples: bool,
    limit: Duration,
) -> Result<u8, Refusal> {
    let command = ["sh", "-c", script].map(Into::into);
    let wanted = Wanted {
        command: &command,
        folder: None,
        samples,
        container: None,
        limit: Some(limit),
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
        let ran = with_a_limit(&rig, TWO, samples, Duration::from_secs(2)).await;
        let refusal = ran.expect_err("late");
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
    let runs = rig.runs();
    until("the end of the rest", || {
        !runs.iter().any(|(run, _)| is_watched(&run.id))
    })
    .await;
}

#[tokio::test]
async fn a_command_that_ends_before_its_limit_leaves_no_watcher() {
    let rig = Rig::new().await;
    for samples in [false, true] {
        assert_eq!(with_a_limit(&rig, "exit 7", samples, LONG).await, Ok(7));
    }
    let runs = rig.runs();
    until("the end of the rest", || {
        !runs.iter().any(|(run, _)| is_watched(&run.id))
    })
    .await;
}

/// One that starts another in the background and ends itself has not ended: what it started still counts.
#[tokio::test]
async fn a_limit_reaches_what_a_command_left_behind() {
    let rig = Rig::new().await;
    let clock = ServerClock::new(&rig.doors.programs());
    let script = "setsid sleep 300 >/dev/null 2>&1 </dev/null & sleep 0.2; exit 0";
    assert_eq!(with_a_limit(&rig, script, false, LONG).await, Ok(0));
    let run = rig.runs().remove(0).0.id;
    assert_eq!(left(&run), 1);
    clock.put_forward(LONG);
    until("its end", || left(&run) == 0).await;
}
