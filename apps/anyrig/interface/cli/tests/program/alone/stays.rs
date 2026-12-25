//! What a person hears whose command stayed with this computer while its provider took the server back. `anyrig run` and
//! `anyrig exec` begin nothing again.

use std::process::Stdio;

use anyrig_types::cause::Cause;

use super::Alone;
use crate::computer::text;

impl Alone {
    /// Runs these words until the script has begun, takes the server back, and gives the code and what was said.
    fn loses(&self, words: &[&str]) -> (Option<i32>, String, String) {
        let script = self.script();
        let words = [words, &["--", "sh", "-c", &script]].concat();
        let mut command = self.computer.command(&words);
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let running = command.spawn().expect("started");
        self.begins();
        self.takes_back();
        let output = running.wait_with_output().expect("ended");
        let (out, err) = (text(&output.stdout), text(&output.stderr));
        (output.status.code(), out.to_owned(), err.to_owned())
    }
}

const TAKEN: i32 = 57;

#[test]
fn a_run_whose_server_was_taken_back_says_so_and_begins_no_other_one() {
    assert_eq!(i32::from(Cause::TakenBack.exit_code()), TAKEN);
    let alone = Alone::new();
    let run = ["run", "--type", "t3.small", "--capacity", "spot", "--yes"];
    let (code, out, err) = alone.loses(&run);
    assert_eq!(code, Some(TAKEN), "{err}");
    assert!(out.starts_with("began at"), "{out}");
    assert!(err.contains("was taken back by its provider"), "{err}");
    assert_eq!(alone.began().len(), 1);
    assert_eq!(alone.computer.cloud().starts(), 1);
    alone.is_over();
}

#[test]
fn a_command_on_a_server_that_was_taken_back_hears_the_true_reason() {
    let alone = Alone::new();
    alone.computer.up("mine", &["--capacity", "spot"]);
    let (code, _, err) = alone.loses(&["exec", "mine"]);
    assert_eq!(code, Some(TAKEN), "{err}");
    assert_eq!(alone.began().len(), 1);
    alone.computer.a_while_later();
    alone.computer.result(&["down", "mine"]);
    alone.is_over();
}
