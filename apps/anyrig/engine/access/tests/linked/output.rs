//! What a script prints, and who reads it.

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use anyrig_access::Ends;
use anyrig_base::stop::Asked;
use anyrig_fake::{Operation, Trouble};
use tokio::time::sleep;

use crate::{
    copies::{Copies, MORE_THAN_FITS, until, write},
    rig::{Heard, Rig},
};

/// More than one call follows a script.
const TURN: Duration = Duration::from_secs(301);
/// More than a step goes on without anybody who follows it.
const ALONE: Duration = Duration::from_secs(121);
/// The machine looks every second whether somebody follows. This is more than enough for one look.
const LOOKED: Duration = Duration::from_secs(10);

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
    let rig = Rig::new().await;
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
    let held = rig.doors.home().join("held");
    write(&held, "");
    let script = format!(
        "seq 2000000 >all; echo up; while [ -e '{}' ]; do sleep 0.05; done; sleep 1; cat all",
        held.display()
    );
    let heard = Heard::default();
    let ends = Ends {
        out: heard.end(),
        ..Ends::default()
    };
    let (words, asked) = (["sh", "-c", &script], Asked::default());
    let home = rig.doors.home();
    let machine = home.parent().expect("the machine");
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), async {
        heard.hears("up").await;
        // The next call begins after the end of the command, so it always finds the code.
        rig.fake.hold_programs(true);
        fs::remove_file(&held).expect("removed");
        until("the code", || has_code(machine)).await;
        rig.fake.hold_programs(false);
    });
    let ran = ran.expect("it ended");
    assert_eq!(ran.exit_code, 0);
    assert!(!ran.is_whole);
    let kept = fs::read(&ran.stdout).expect("kept").len();
    assert!(kept < 14_000_000, "{kept} bytes");
}

/// Whether a call still runs on this machine. Python reads what it runs from its input then.
fn is_called(machine: &Path) -> bool {
    let its = format!("FAKE_MACHINE={}", machine.display());
    let all = fs::read_dir("/proc").expect("Linux").flatten();
    all.into_iter().any(|one| {
        let read = |name: &str| fs::read(one.path().join(name)).unwrap_or_default();
        read("cmdline") == b"python3\0-\0"
            && read("environ")
                .split(|byte| *byte == 0)
                .any(|word| word == its.as_bytes())
    })
}

/// Whether a command on this machine has ended, and its code is written down there.
fn has_code(folder: &Path) -> bool {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.into_iter().any(|one| {
        let is_folder = one.file_type().is_ok_and(|its| its.is_dir());
        one.file_name() == "code" || is_folder && has_code(&one.path())
    })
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
    let held = rig.doors.home().join("held");
    let script = format!(
        "for i in 1 2 3 4; do echo $i; >'{0}'; while [ -e '{0}' ]; do sleep 0.05; done; done; exit 3",
        held.display()
    );
    let heard = Heard::default();
    let ends = Ends {
        out: heard.end(),
        ..Ends::default()
    };
    let (words, asked) = (["sh", "-c", &script], Asked::default());
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), async {
        for turn in 1..=4 {
            heard.hears(&format!("{turn}\n")).await;
            until("the next line waits", || held.exists()).await;
            let calls = rig.doors.taken();
            rig.fake.pass_on(&rig.more.id, TURN * turn);
            until("the next call", || rig.doors.taken() > calls).await;
            fs::remove_file(&held).expect("removed");
        }
    });
    let ran = ran.expect("it ran");
    assert!(ran.is_whole);
    assert_eq!(ran.exit_code, 3);
    assert_eq!(heard.bytes(), b"1\n2\n3\n4\n");
}

/// The computer with anyrig is off. The input of a step ends there, as with a connection of ssh, and so does the step.
/// A command of the person goes on.
#[tokio::test]
async fn without_anybody_there_a_step_ends_and_a_command_goes_on() {
    let copies = Copies::with_a_copy().await;
    let rig = &copies.rig;
    let marks = ["begun", "up", "held", "done"].map(|name| rig.doors.home().join(name));
    let [begun, up, held, done] = &marks;
    write(held, "");
    // It prints all the time, because it would end at that when nobody took it any more.
    let script = format!(
        "echo x >'{}'; while [ -e '{}' ]; do echo on; sleep 0.05; done; echo on; echo x >'{}'",
        up.display(),
        held.display(),
        done.display()
    );
    let words = ["sh", "-c", &script];
    fs::write(copies.here("app/big"), vec![7; MORE_THAN_FITS]).expect("written");
    copies.program(
        "tar",
        &format!(
            "echo $$ >'{0}.new'; mv '{0}.new' '{0}'; exec cat >/dev/null",
            begun.display()
        ),
    );
    let gone = async {
        until("both of them", || begun.exists() && up.exists()).await;
        rig.doors.cut();
    };
    let asked = Asked::default();
    let command = rig.run_with(&words, Some("/"), Ends::default(), &asked);
    // Given up from outside, as when the program is killed.
    tokio::select! {
        ended = async { tokio::join!(command, copies.push()) } => panic!("too early: {ended:?}"),
        () = gone => {}
    }
    let process = fs::read_to_string(begun).expect("it began");
    let process = Path::new("/proc").join(process.trim());
    // The last calls go on there until their turn is over, and only then the step is alone. In all that is less than a
    // step waits for more input.
    let home = rig.doors.home();
    let machine = home.parent().expect("the machine");
    rig.fake.pass_on(&rig.more.id, TURN);
    until("the end of the last calls", || !is_called(machine)).await;
    rig.fake.pass_on(&rig.more.id, TURN + ALONE);
    // On a slow computer the machine may see the last of these calls only now, and counts from there.
    let start = Instant::now();
    until("the first look", || {
        !process.exists() || start.elapsed() > LOOKED
    })
    .await;
    rig.fake.pass_on(&rig.more.id, TURN + ALONE * 2);
    until("the end of the step", || !process.exists()).await;
    // The command was there all the time, and comes to its own end.
    fs::remove_file(held).expect("removed");
    until("the end of the command", || done.exists()).await;
}
