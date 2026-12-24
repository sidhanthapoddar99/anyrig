//! `anyrig ssh` in a real terminal.

use anyrig_fake::PROMPT;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;

use crate::{
    computer::{Computer, text},
    pty::Pty,
};

const SIZE: (u16, u16) = (120, 40);
const LIMIT: &str = "demo ends by itself in ";

/// A shell on the server that takes words by now.
fn open(computer: &Computer) -> Pty {
    let pty = Pty::start(&computer.command(&["ssh", "demo"]), SIZE, true);
    // What is typed before that may be lost.
    pty.wait_for(PROMPT, 0);
    pty.write("echo ready-$((40+2))\n");
    pty.wait_for("ready-42", 0);
    pty
}

fn code(pty: &mut Pty) -> Option<i32> {
    pty.ended().code()
}

#[test]
fn a_shell_opens_and_its_code_is_the_programs() {
    let computer = Computer::ready();
    computer.up("demo", &["--yes"]);
    for its in [0, 7, 255] {
        let mut pty = open(&computer);
        let said = pty.text();
        let first = said.lines().next().expect("a line");
        assert!(
            first.contains("demo ends by itself") && first.contains(", in 4h 00m"),
            "{first}"
        );
        pty.write(&format!("exit {its}\n"));
        assert_eq!(code(&mut pty), Some(its));
    }
}

#[test]
fn a_shell_whose_connection_breaks_says_so() {
    let computer = Computer::ready();
    computer.up("demo", &["--yes"]);
    let mut pty = open(&computer);
    computer.doors.as_ref().expect("doors").cut();
    assert_eq!(
        code(&mut pty),
        Some(Cause::ConnectionLost.exit_code().into())
    );
    assert!(pty.text().contains("the shell on it is gone"));
}

#[test]
fn it_warns_once_when_ten_minutes_are_left() {
    let computer = Computer::ready();
    computer.up("demo", &["--yes", "--for", "1h"]);
    let mut pty = open(&computer);
    let pass = |minutes| {
        let time = SignedDuration::from_mins(minutes);
        computer.cloud().pass_time(time);
    };
    pass(45);
    // More time that it got from another terminal counts.
    computer.result(&["extend", "demo", "--for", "1h", "--yes"]);
    pass(10);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!pty.text().contains(LIMIT), "{}", pty.text());
    pass(56);
    let from = pty.wait_for(LIMIT, 0);
    pty.wait_for("anyrig extend rec_", from);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(pty.text().matches(LIMIT).count(), 1);
    pty.write("exit\n");
    assert_eq!(code(&mut pty), Some(0));
}

#[test]
fn a_shell_needs_a_person() {
    let computer = Computer::ready();
    computer.up("demo", &["--yes"]);
    let error = computer.refused(&["ssh", "demo"], Cause::Usage);
    let fix = error["fix"].as_str().expect("text");
    assert!(fix.contains("anyrig exec demo -- "), "{fix}");
    let output = computer.run(&["ssh"]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
}
