//! How an answer reaches a person or a program.

use std::{
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

use anyrig_inventory::view::Problem;
use anyrig_types::{answer::Envelope, cause::Refusal, words::clean};
use serde::Serialize;

/// What a command found out: its fields are the JSON answer, and `text` is what a person reads.
pub(crate) trait Answer: Serialize {
    fn text(&self) -> String;
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Output {
    pub(crate) json: bool,
}

impl Output {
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
        let code = ExitCode::from(refusal.cause.exit_code());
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

fn json(value: &impl Serialize) -> Result<String, Refusal> {
    serde_json::to_string(value)
        .map_err(|e| Refusal::internal(format!("The answer could not be written: {e}")))
}
