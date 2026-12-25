//! When the loop beside a job saves. It runs here as on a server, with a clock that a test moves at one exact moment.

use std::{
    fs,
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::SAVE;

/// The job began then, by the server's clock.
const BEGAN: i64 = 1_767_225_600;
/// The loop saves every ten minutes.
const EVERY: i64 = 600;
/// So often the loop looks at the clock before a test says that it saves nothing.
const LOOKS: usize = 20;

/// The folder of a job on its server, with a bucket that takes everything.
struct There(tempfile::TempDir);

impl There {
    /// `at_pause` is shell code that runs in each pause of the loop, and `$n` is the number of the pause. `at_rest`
    /// runs right after a save is written down. Both can move the clock with `clock`.
    fn new(now: i64, at_pause: &str, at_rest: &str) -> Self {
        let there = Self(tempfile::tempdir().expect("a folder"));
        for folder in ["bin", "job/save", "work"] {
            fs::create_dir_all(there.at(folder)).expect("made");
        }
        let folder = there.at("work").display().to_string();
        let plan = format!(
            "saves=1\nresults=0\noff=0\nevery={EVERY}\nend=0\nmost=1048576\npiece=1048576\n"
        );
        for (name, text) in [
            ("clock", now.to_string()),
            ("job/started", BEGAN.to_string()),
            // The shell beside the job is this program, so it runs until the test is over.
            ("job/pid", std::process::id().to_string()),
            ("job/folder", folder),
            ("job/save/plan", plan),
            ("job/save/paths", "file\n".to_owned()),
            ("job/save/names.awk", "{ print }\n".to_owned()),
            ("work/file", "what the job did\n".to_owned()),
        ] {
            fs::write(there.at(name), text).expect("written");
        }
        for place in ["a", "b"] {
            for piece in ["whole", "0001"] {
                let name = format!("job/save/l-{place}-{piece}");
                fs::write(there.at(&name), "url\n").expect("written");
            }
        }
        let clock = there.at("clock").display().to_string();
        let pauses = there.at("pauses").display().to_string();
        let clock_moves = format!("clock() {{ echo $(($(cat '{clock}') + $1)) >'{clock}'; }}");
        there.program("date", &format!("exec cat '{clock}'"));
        there.program("curl", "printf 200");
        there.program(
            "sleep",
            &format!(
                "{clock_moves}\necho >>'{pauses}'\nn=$(($(wc -l <'{pauses}')))\n{at_pause}\nexec /bin/sleep 0.01"
            ),
        );
        there.program(
            "rm",
            &format!("{clock_moves}\ncase $* in *busy-*) {at_rest};; esac\nexec /bin/rm \"$@\""),
        );
        there
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn program(&self, name: &str, text: &str) {
        let path = self.at("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).expect("written");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    /// Runs the loop until so many saves are written down, or until it has looked at the clock often enough for them.
    /// It gives when each save was made.
    fn saves(&self, wanted: usize) -> Vec<i64> {
        let path = std::env::var("PATH").unwrap_or_default();
        let shell = Command::new("sh")
            .args(["-c", SAVE, "save.sh"])
            .args([self.at("job"), "loop".into()])
            .env("PATH", format!("{}:{path}", self.at("bin").display()))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let running = Running(shell.expect("sh starts"));
        let lines = |name: &str| {
            let text = fs::read_to_string(self.at(name)).unwrap_or_default();
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let end = Instant::now() + Duration::from_secs(60);
        while lines("job/save/log").len() < wanted && lines("pauses").len() < LOOKS {
            assert!(Instant::now() < end, "the loop stands still");
            thread::sleep(Duration::from_millis(5));
        }
        drop(running);
        let made = |line: &String| {
            assert!(line.ends_with(" whole"), "{line}");
            let at = line.split(' ').nth(2).and_then(|at| at.parse().ok());
            at.expect("a time")
        };
        lines("job/save/log").iter().map(made).collect()
    }
}

/// Ends with the test, also with one that failed.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// On a busy server the loop can begin long after the job. The time until its first save began with the job.
#[test]
fn the_first_save_is_due_by_the_beginning_of_the_job_and_not_of_the_loop() {
    let there = There::new(BEGAN + EVERY, "", "");
    assert_eq!(there.saves(1), [BEGAN + EVERY]);
    let there = There::new(BEGAN + EVERY - 1, "", "");
    assert_eq!(there.saves(1), [0; 0], "it is not due yet");
}

/// Whoever reads that a save is there counts from the time in that line, and so does the loop.
#[test]
fn the_next_save_is_due_by_the_time_that_the_one_before_was_written_down_with() {
    let due = "[ \"$n\" != 1 ] || clock 600";
    let once = "[ -e \"$0.once\" ] || { : >\"$0.once\"; clock 600; }";
    let there = There::new(BEGAN, due, once);
    assert_eq!(there.saves(2), [BEGAN + EVERY, BEGAN + 2 * EVERY]);
}

/// A new server may find out after some minutes that its clock was an hour ahead. That hour is no pause.
#[test]
fn a_clock_that_is_put_back_puts_no_save_off() {
    let back = "[ \"$n\" != 1 ] || clock -3600; [ \"$n\" != 3 ] || clock 600";
    let there = There::new(BEGAN, back, "");
    assert_eq!(there.saves(1), [BEGAN - 3600 + EVERY]);
}
