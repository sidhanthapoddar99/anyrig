//! What a script prints, and who reads it.

use std::{fs, time::Duration};

use anyrig_access::Ends;
use anyrig_base::stop::Asked;
use anyrig_fake::{Operation, Trouble};
use tokio::time::{Instant, sleep, timeout};

use crate::{
    copies::{Copies, until},
    rig::{Heard, Rig},
};

/// Prints this many lines of a hundred bytes, each with its number, so that a hole or a second copy shows.
const LINES: &str = "seq -f %099.0f 1 $1; seq -f %099.0f 1 $2 >&2";

fn lines(count: usize) -> Vec<u8> {
    (1..=count)
        .flat_map(|at| format!("{at:099}\n").into_bytes())
        .collect()
}

/// Runs the lines, and says whether both streams came whole and in order.
async fn assert_whole(rig: &Rig, out: usize, err: usize) {
    let (out_lines, err_lines) = (out.to_string(), err.to_string());
    let ran = rig
        .try_run(&["sh", "-c", LINES, "sh", &out_lines, &err_lines])
        .await
        .expect("it ran");
    assert!(ran.is_whole);
    assert_eq!(ran.exit_code, 0);
    for (file, count) in [(&ran.stdout, out), (&ran.stderr, err)] {
        let (kept, whole) = (fs::read(file).expect("kept"), lines(count));
        let differs = kept
            .iter()
            .zip(&whole)
            .position(|(one, other)| one != other);
        assert_eq!((kept.len(), differs), (whole.len(), None), "{file:?}");
    }
}

/// More than one file of each stream there, and more than one part of each file.
#[tokio::test]
async fn much_output_is_read_as_files() {
    let rig = Rig::new().await;
    rig.fake.make_trouble(Operation::LinkRead, Trouble::Offline);
    assert_whole(&rig, 260_000, 90_000).await;
    assert_eq!(
        rig.fake.waiting(Operation::LinkRead),
        0,
        "nothing read a file"
    );
}

#[tokio::test]
async fn when_no_file_can_be_read_it_is_printed() {
    let mut rig = Rig::new().await;
    rig.limits.lost = Duration::from_secs(30);
    for _ in 0..40 {
        rig.fake.make_trouble(Operation::LinkRead, Trouble::Offline);
    }
    assert_whole(&rig, 120_000, 10).await;
    let left = rig.fake.waiting(Operation::LinkRead);
    assert_eq!(left, 37, "each try asks for a quarter");
}

/// The word with the code comes on one stream, and the other one is much longer.
#[tokio::test]
async fn output_that_never_came_is_not_called_whole() {
    let mut rig = Rig::new().await;
    // Less than the wait before the next try. A step forward, such as the code, gives it one more.
    rig.limits.lost = Duration::from_millis(500);
    for _ in 0..40 {
        rig.fake.make_trouble(Operation::LinkRead, Trouble::Offline);
    }
    // It comes at once and after a silence, so that whoever reads it there falls behind and has to name the files,
    // however busy this computer is.
    let script = "seq 2000000 >all; sleep 1; cat all";
    let ran = rig.try_run(&["sh", "-c", script]).await;
    let ran = ran.expect("it ended");
    assert_eq!(ran.exit_code, 0);
    assert!(!ran.is_whole);
    let kept = fs::read(&ran.stdout).expect("kept").len();
    assert!(kept < 14_000_000, "{kept} bytes");
}

#[tokio::test]
async fn a_connection_that_comes_back_brings_the_rest() {
    let rig = Rig::new().await;
    let heard = Heard::default();
    let ends = Ends {
        out: heard.end(),
        ..Ends::default()
    };
    let script = "for i in 1 2 3 4 5 6 7 8 9; do echo line $i; sleep 0.1; done";
    let asked = Asked::default();
    let words = ["sh", "-c", script];
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), async {
        for line in ["line 2", "line 5"] {
            heard.hears(line).await;
            rig.doors.cut();
            sleep(Duration::from_millis(250)).await;
            rig.mend();
        }
    });
    assert!(ran.expect("it ran").is_whole);
    let all: String = (1..=9).map(|i| format!("line {i}\n")).collect();
    assert_eq!(String::from_utf8(heard.bytes()).expect("text"), all);
}

/// A call follows a script for some minutes only, so that nothing runs on for somebody who is gone. A command that
/// takes longer is followed by the next call.
#[tokio::test]
async fn a_command_goes_on_from_one_call_to_the_next() {
    let rig = Rig::new().await;
    // A turn is over after a second then.
    rig.fake.hurry(&rig.more.id, 300);
    let script = "for i in 1 2 3 4 5 6 7; do echo $i; sleep 0.5; done; exit 3";
    let (code, out, _) = rig.run(&["sh", "-c", script]).await;
    assert_eq!((code, out.as_str()), (3, "1\n2\n3\n4\n5\n6\n7\n"));
}

/// The computer with anyrig is off. The input of a step ends there, as with a connection of ssh, and so does the step.
/// A command of the person goes on.
#[tokio::test]
async fn without_anybody_there_a_step_ends_and_a_command_goes_on() {
    let copies = Copies::with_a_copy().await;
    let rig = &copies.rig;
    rig.fake.hurry(&rig.more.id, 100);
    let (begun, done) = (
        rig.doors.home().join("begun"),
        rig.doors.home().join("done"),
    );
    let script = format!("sleep 3; echo x >'{}'", done.display());
    let words = ["sh", "-c", &script];
    fs::write(copies.here("app/big"), vec![7; 40_000_000]).expect("written");
    copies.program(
        "tar",
        &format!(
            "echo $$ >'{0}.new'; mv '{0}.new' '{0}'; exec cat >/dev/null",
            begun.display()
        ),
    );
    let gone = async {
        until("the stream", || begun.exists()).await;
        rig.doors.cut();
    };
    // Given up from outside, as when the program is killed.
    let killed = timeout(Duration::from_secs(4), async {
        let asked = Asked::default();
        let command = rig.run_with(&words, Some("/"), Ends::default(), &asked);
        tokio::join!(command, copies.push(), gone)
    });
    let _ = killed.await;
    let process = fs::read_to_string(&begun).expect("it began");
    let process = std::path::Path::new("/proc").join(process.trim());
    let since = Instant::now();
    while process.exists() {
        assert!(since.elapsed() < Duration::from_secs(20), "it still runs");
        sleep(Duration::from_millis(20)).await;
    }
    until("the end of the command", || done.exists()).await;
}
