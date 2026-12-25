//! The question before anything that costs money or ends a server.

use std::io::{self, IsTerminal, Write};

use anyrig_actions::{
    Engine,
    strangers::{Question, nobody_agreed},
};
use anyrig_types::cause::{Cause, Refusal};
use rustix::termios::{QueueSelector, tcflush};

use crate::output::Output;

/// How a command goes on once it has shown what it would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Consent {
    /// The person said it in advance, or a program asks, which has nobody to answer.
    Given,
    Ask,
}

impl Consent {
    /// Found out before anything is done, because a command that nobody can answer must not even begin.
    pub(crate) fn of(yes: bool, output: Output) -> Result<Self, Refusal> {
        if yes || output.json {
            Ok(Self::Given)
        } else if io::stdin().is_terminal() && io::stdout().is_terminal() {
            Ok(Self::Ask)
        } else {
            Err(Refusal::new(
                Cause::Usage,
                "This asks before it does anything, and there is no terminal to ask in",
                "Add --yes to do it without a question, or --dry-run to only see what it would do",
            ))
        }
    }

    /// Waits for the whole name of something, for a question that a quick `y` must not answer.
    pub(crate) fn type_name(name: &str, otherwise: &str) -> Result<(), Refusal> {
        let _ = tcflush(io::stdin(), QueueSelector::IFlush);
        let mut out = io::stdout().lock();
        let _ = write!(out, "\nWhen this is right, type the whole name {name}: ")
            .and_then(|()| out.flush());
        let mut answer = String::new();
        let read = io::stdin().read_line(&mut answer);
        if read.is_ok() && answer.trim() == name {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Stopped,
            format!("The answer was not {name}, so {otherwise}"),
            "Ask again, and type the whole name",
        ))
    }

    /// Puts the question, when there is one. Only `y` goes on.
    pub(crate) fn ask(self, question: &str, otherwise: &str) -> Result<(), Refusal> {
        if self == Self::Given {
            return Ok(());
        }
        // What was typed before the question stood there is no answer to it.
        let _ = tcflush(io::stdin(), QueueSelector::IFlush);
        let mut out = io::stdout().lock();
        let _ = write!(out, "\n{question} Type y for yes: ").and_then(|()| out.flush());
        let mut answer = String::new();
        let read = io::stdin().read_line(&mut answer);
        if read.is_ok() && answer.trim() == "y" {
            return Ok(());
        }
        Err(Refusal::new(
            Cause::Stopped,
            format!("The answer was not y, so {otherwise}"),
            "Ask again, and answer with y",
        ))
    }
}

/// Puts the question that stands before a copy to a stranger's machine, and keeps the yes. A program has nobody to
/// answer, so it is told how a person can.
pub(crate) fn ask_for_strangers(
    engine: &Engine,
    question: &Question,
    otherwise: &str,
    by_hand: &str,
    output: Output,
) -> Result<(), Refusal> {
    if output.json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(nobody_agreed(otherwise, by_hand));
    }
    Consent::Ask.ask(&question.text, otherwise)?;
    engine.agreed(question)
}
