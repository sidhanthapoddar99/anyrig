//! `anyrig tui` in a real terminal: it takes the terminal, and gives it back on every way out.

#[path = "../../tui/src/testing/pty.rs"]
mod pty;

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

use pty::Pty;
use rustix::process::Signal;
use tempfile::TempDir;

const SIZE: (u16, u16) = (120, 40);
/// The screen, then a paste as text.
const TAKEN: &str = "\x1b[?1049h\x1b[?2004h";
const MOUSE: &str = "\x1b[?1000h";
/// The shell waits for a line, and takes a paste as text.
const PROMPT: &str = "\x1b[?2004h";
const PROGRAM: &str = env!("CARGO_BIN_EXE_anyrig");

fn home() -> TempDir {
    let dir = tempfile::tempdir().expect("a folder");
    for folder in ["user", "releases", "home"] {
        fs::create_dir(dir.path().join(folder)).expect("made");
    }
    // It refuses a home that other users can open.
    let private = fs::Permissions::from_mode(0o700);
    fs::set_permissions(dir.path().join("home"), private).expect("private");
    dir
}

fn command(program: &str, words: &[&str], dir: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .args(words)
        .env("HOME", dir.join("user"))
        .env("ANYRIG_HOME", dir.join("home"))
        .env("ANYRIG_RELEASES", dir.join("releases"));
    command
}

/// It is open, with its first numbers and the mouse on.
fn open(dir: &Path, page: &str) -> Pty {
    let pty = Pty::start(&command(PROGRAM, &["tui", page], dir), SIZE, true);
    pty.wait_for(TAKEN, 0);
    pty.wait_for(MOUSE, 0);
    pty.wait_for("read just now", 0);
    assert!(pty.is_raw());
    pty
}

#[test]
fn it_opens_shows_the_first_steps_and_quits() {
    for key in ["q", "\x03"] {
        let dir = home();
        let mut pty = open(dir.path(), "overview");
        pty.wait_for("Begin here", 0);
        pty.write(key);
        assert!(pty.ended().success());
        let after = pty.given_back().replace("\x1b[?25h", "");
        assert_eq!(after, "", "it says nothing after a good end");
    }
}

#[test]
fn the_system_can_end_it_and_gets_the_terminal_back() {
    for signal in [Signal::TERM, Signal::HUP, Signal::INT] {
        let dir = home();
        let mut pty = open(dir.path(), "servers");
        pty.signal(signal);
        assert!(pty.ended().success(), "{signal:?}");
        pty.given_back();
    }
}

#[test]
fn closing_the_window_ends_it() {
    let dir = home();
    let mut pty = open(dir.path(), "servers");
    pty.close();
    pty.ended();
}

/// The shell sets modes of its own meanwhile, so each one has to be taken again.
#[test]
fn it_pauses_for_the_shell_and_takes_everything_again() {
    let dir = home();
    let shell = command("bash", &["--norc", "--noprofile", "-i"], dir.path());
    let mut pty = Pty::start(&shell, SIZE, true);
    pty.write(&format!("'{PROGRAM}' tui servers\n"));
    pty.wait_for("read just now", 0);
    pty.wait_for(MOUSE, 0);
    let mut from = pty.now();
    for round in 0..2 {
        pty.write("\x1a");
        from = pty.wait_for("\x1b[?1049l", from);
        from = pty.wait_for("Stopped", from);
        pty.write(&format!("echo shell-$((40+{round}))\n"));
        from = pty.wait_for(&format!("shell-{}", 40 + round), from);
        pty.write("fg\n");
        from = pty.wait_for(TAKEN, from);
        from = pty.wait_for(MOUSE, from);
        // Everything is drawn again, also what did not change.
        from = pty.wait_for("Overview", from);
        pty.wait_for("Running", from);
        assert!(pty.is_raw());
    }
    pty.write("q");
    from = pty.wait_for("\x1b[?1049l", from);
    // The program still reads keys until it has ended. Only then does the shell say that it listens.
    from = pty.wait_for(PROMPT, from);
    pty.write("echo code-$?\n");
    pty.wait_for("code-0", from);
    pty.write("exit\n");
    pty.ended();
}

/// It asks the terminal for its background, and the answer comes the way keys do.
#[test]
fn it_follows_a_light_terminal_and_takes_the_answer_for_no_key() {
    let dir = home();
    let pty = Pty::start(&command(PROGRAM, &["tui"], dir.path()), SIZE, true);
    pty.wait_for("\x1b]11;?", 0);
    pty.write("\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b[?62;22c");
    pty.wait_for("48;2;255;255;255", 0);
    pty.wait_for("Begin here", 0);
    assert!(!pty.text().contains("48;2;0;0;0m"));
}

#[test]
fn no_color_means_no_color() {
    let dir = home();
    let mut plain = command(PROGRAM, &["tui"], dir.path());
    plain.env("NO_COLOR", "1");
    let pty = Pty::start(&plain, SIZE, true);
    pty.wait_for("Begin here", 0);
    // Only bold, dim, reversed and the like are left: numbers below 30, and 39 and 49 for "no colour".
    let text = pty.text();
    for part in text.split("\x1b[").skip(1) {
        let Some((codes, _)) = part.split_once('m') else {
            continue;
        };
        for code in codes.split(';').filter_map(|code| code.parse::<u8>().ok()) {
            assert!(code < 30 || matches!(code, 39 | 49 | 59), "{codes}");
        }
    }
}

#[test]
fn a_question_mark_opens_the_help_and_leaves_it() {
    let dir = home();
    let pty = open(dir.path(), "servers");
    let from = pty.now();
    pty.write("?");
    let from = pty.wait_for("everywhere", from);
    pty.write("?");
    pty.wait_for("Running", from);
}

#[test]
fn it_follows_the_size_of_the_window() {
    let dir = home();
    let pty = open(dir.path(), "overview");
    let from = pty.now();
    pty.resize((60, 12));
    pty.wait_for("anyrig needs a window of 80 by 22", from);
    let from = pty.now();
    pty.resize((140, 45));
    pty.wait_for("Begin here", from);
}

#[test]
fn a_cap_that_is_typed_there_stands_in_the_file() {
    let dir = home();
    let pty = open(dir.path(), "settings/limits");
    pty.write("jj\r");
    // One word alone, because a space that was there already is not written again.
    pty.wait_for("dollars,", 0);
    pty.write("12.5\r");
    pty.wait_for("Saved.", 0);
    let file = fs::read_to_string(dir.path().join("home/config.toml")).expect("a file");
    assert!(file.contains("12.5"), "{file}");
}

#[test]
fn a_wrong_file_is_shown_with_its_line() {
    let dir = home();
    let file = dir.path().join("home/config.toml");
    fs::write(&file, "[caps]\ndya = 3\n").expect("written");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("private");
    let pty = Pty::start(
        &command(PROGRAM, &["tui", "health"], dir.path()),
        SIZE,
        true,
    );
    pty.wait_for("dya", 0);
}
