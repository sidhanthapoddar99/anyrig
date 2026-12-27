//! A panic and a terminal that takes nothing, in a real terminal. The program there is this test program
//! again, because the real one never fails on purpose.

use std::{
    env,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    time::{Duration, Instant},
};

use anyrig_actions::jobs::Job;
use anyrig_inventory::view::Snapshot;
use anyrig_types::cause::Refusal;
use rustix::process::Signal;
use serde_json::Value;

use super::Owned;
use crate::{
    app::work::{Answer, Ask},
    events::{self, source::Source},
    testing::{pty::Pty, samples},
};

const PART: &str = "ANYRIG_TUI_TEST_PART";

/// It fails the second time it is read.
#[derive(Default)]
struct Failing {
    was_read: AtomicBool,
    may_fail: bool,
}

impl Source for Failing {
    fn read(&self) -> Result<Snapshot, Refusal> {
        let again = self.was_read.swap(true, Ordering::SeqCst);
        assert!(!(again && self.may_fail), "the numbers failed on purpose");
        Ok(samples::full())
    }

    fn change(&self, _: &str, _: &Value) -> Result<(), Refusal> {
        Ok(())
    }

    fn ask(&self, _: Ask) -> Answer {
        Answer::Told(Ok(()))
    }

    fn jobs(&self) -> Vec<Job> {
        Vec::new()
    }
}

fn run(may_fail: bool) -> Result<(), Refusal> {
    let source = Failing {
        may_fail,
        ..Failing::default()
    };
    events::run(Arc::new(source), channel().1, "k".to_owned(), (0, 0))
}

#[test]
#[ignore = "the other tests start it in a terminal"]
fn child() {
    match env::var(PART).as_deref() {
        Ok("screen") => {
            let _screen = Owned::enter().expect("a terminal");
            panic!("the screen failed on purpose");
        }
        Ok("numbers") => {
            let refusal = run(true).expect_err("a refusal");
            println!("ENDED: {}", refusal.message);
        }
        Ok("steady") => run(false).expect("a good end"),
        _ => {}
    }
}

fn start(part: &str, reads: bool) -> Pty {
    let mut command = Command::new(env::current_exe().expect("this program"));
    command
        .args(["--exact", "terminal::tests::child"])
        .args(["--ignored", "--nocapture"])
        .env(PART, part);
    Pty::start(&command, (100, 30), reads)
}

#[test]
fn a_panic_of_the_screen_gives_the_terminal_back_before_it_says_why() {
    let mut pty = start("screen", true);
    assert!(!pty.ended().success());
    pty.wait_for("the screen failed on purpose", 0);
    let after = pty.given_back();
    assert!(after.contains("the screen failed on purpose"), "{after}");
}

#[test]
fn a_panic_of_another_thread_ends_the_screen_and_its_message_can_be_read() {
    let mut pty = start("numbers", true);
    pty.wait_for("Needs attention", 0);
    pty.write("r");
    pty.wait_for("ENDED: The terminal UI stopped", 0);
    assert!(pty.ended().success());
    let after = pty.given_back();
    assert!(after.contains("the numbers failed on purpose"), "{after}");
}

/// The write to such a terminal never comes back, so the screen's thread cannot end by itself.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "a Mac ends no leader of a session before its terminal took everything"
)]
fn it_ends_even_when_the_terminal_takes_no_output() {
    let mut pty = start("steady", false);
    // Enough pages to fill everything between the program and the window.
    std::thread::sleep(Duration::from_secs(2));
    for _ in 0..60 {
        pty.write("23456789");
    }
    std::thread::sleep(Duration::from_secs(1));
    let told = Instant::now();
    pty.signal(Signal::TERM);
    assert!(
        !pty.ended().success(),
        "it was not stuck, so this proves nothing"
    );
    assert!(told.elapsed() < Duration::from_secs(10));
    assert!(!pty.is_raw());
}
