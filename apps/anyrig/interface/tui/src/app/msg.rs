//! What can happen, and what the program has to do about it.

use anyrig_actions::jobs::Job;
use anyrig_inventory::view::Snapshot;
use anyrig_types::cause::Refusal;
use crossterm::event::{KeyEvent, MouseEvent};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;

use super::work::{Answer, Ask};

#[derive(Debug)]
pub(crate) enum Msg {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste(String),
    Resized(u16, u16),
    /// What time it is.
    Tick(Timestamp),
    /// Where this computer is now, asked with every read.
    Zone(TimeZone),
    /// What was read, or why it could not be.
    Read(Result<Box<Snapshot>, Refusal>),
    /// Everything that is at work or was done lately.
    Jobs(Vec<Job>),
    /// What the engine says to the question with this number.
    Heard {
        number: u64,
        answer: Box<Answer>,
    },
    /// A change was made or refused, and what stands there now.
    Changed(Result<Result<Box<Snapshot>, Refusal>, Refusal>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Quit,
    /// Give the terminal back and stop until the shell lets the program go on.
    Pause,
    Read,
    Change {
        key: &'static str,
        value: Value,
    },
    /// A question to the engine, or work for it. The answer comes back with the number.
    Ask {
        number: u64,
        ask: Box<Ask>,
    },
    /// Whether the terminal reports the mouse.
    Mouse(bool),
}
