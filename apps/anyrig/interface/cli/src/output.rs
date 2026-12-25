//! How an answer reaches a person or a program.

use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

use anyrig_inventory::view::{Notice, Problem};
use anyrig_types::{
    answer::Envelope,
    cause::{Cause, Refusal},
    words::clean,
};
use serde::Serialize;

/// What a command found out: its fields are the JSON answer, and `text` is what a person reads.
pub(crate) trait Answer: Serialize {
    fn text(&self) -> String;
}

/// The commands that end with the code of another program: a command on a server, or a provider's own.
const RUNNERS: [&str; 3] = ["exec", "run", "cli"];

/// What those end with when anyrig itself was asked wrongly or is broken. Its own codes for that are
/// 1 and 2, and nearly every other program uses those too.
pub(crate) const NOT_THE_COMMAND: u8 = 125;

/// Whether these words, which stand before the two dashes, name such a command. Waiting for a job is one too.
fn is_a_runner<'w>(words: impl Iterator<Item = &'w OsString>) -> bool {
    let mut names = words.filter(|word| !word.as_encoded_bytes().starts_with(b"-"));
    let Some(first) = names.next() else {
        return false;
    };
    let is_jobs = first == "jobs" || first == "job";
    RUNNERS.iter().any(|one| first == *one)
        || (is_jobs && names.next().is_some_and(|word| word == "wait"))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Output {
    pub(crate) json: bool,
    /// The exit code is that of another program, unless anyrig itself fails.
    pub(crate) is_exec: bool,
}

impl Output {
    /// What the words of the command line ask for. Those behind two dashes are for another program.
    pub(crate) fn for_words(words: &[OsString]) -> Self {
        let own = || words.iter().skip(1).take_while(|word| *word != "--");
        Self {
            json: own().any(|word| word == "--json"),
            is_exec: is_a_runner(own()),
        }
    }

    /// The exit code for this cause.
    pub(crate) fn code(self, cause: Cause) -> u8 {
        match cause {
            Cause::Internal | Cause::Usage if self.is_exec => NOT_THE_COMMAND,
            cause => cause.exit_code(),
        }
    }

    pub(crate) fn answer(self, answer: &impl Answer) -> Result<(), Refusal> {
        if self.json {
            self.print(&json(&Envelope::new(Ok(answer)))?);
        } else {
            self.print(&answer.text());
        }
        Ok(())
    }

    /// Says why, and gives the exit code for it.
    pub(crate) fn refuse(self, refusal: Refusal) -> ExitCode {
        let code = ExitCode::from(self.code(refusal.cause));
        if self.json {
            if let Ok(text) = json(&Envelope::<()>::new(Err(refusal))) {
                self.print(&text);
            }
        } else {
            self.note(&format!("{}.", refusal.message.trim_end_matches('.')));
            self.note(&format!("To fix it: {}", refusal.fix));
        }
        code
    }

    /// One line beside the answer. It never goes where a program reads.
    pub(crate) fn note(self, text: &str) {
        let _ = writeln!(io::stderr(), "anyrig: {text}");
    }

    /// A text for a person whose output goes to a command on a server.
    pub(crate) fn beside(self, text: &str) {
        let _ = writeln!(io::stderr(), "{}", text.trim_end());
    }

    /// The same as a note, while a shell on a server has the terminal.
    pub(crate) fn note_in_a_shell(self, text: &str) {
        let _ = write!(io::stderr(), "\r\nanyrig: {text}\r\n");
    }

    /// Whether a person sees both the answer and the notes.
    pub(crate) fn has_a_reader(self) -> bool {
        !self.json && io::stdout().is_terminal() && io::stderr().is_terminal()
    }

    /// Writes at once. A reader that went away, such as `head`, is no error.
    pub(crate) fn print(self, text: &str) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{}", text.trim_end()).and_then(|()| out.flush());
    }
}

/// What needs a person, below any other text.
pub(crate) fn problems(problems: &[Problem]) -> String {
    let text = |problem: &Problem| {
        let Refusal { message, fix, .. } = &problem.refusal;
        format!("\nProblem: {}\nTo fix it: {}\n", clean(message), clean(fix))
    };
    problems.iter().map(text).collect()
}

/// What is worth a word although nothing is wrong, below any other text.
pub(crate) fn notices(notices: &[Notice]) -> String {
    let text = |its: &Notice| format!("\nNote: {}. {}\n", clean(&its.message), clean(&its.fix));
    notices.iter().map(text).collect()
}

fn json(value: &impl Serialize) -> Result<String, Refusal> {
    serde_json::to_string(value)
        .map_err(|e| Refusal::internal(format!("The answer could not be written: {e}")))
}
