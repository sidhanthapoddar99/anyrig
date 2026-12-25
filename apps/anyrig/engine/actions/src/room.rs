//! What is left of the caps, in words.

use anyrig_inventory::view::Span;
use anyrig_types::{money::Usd, words::left};
use schemars::JsonSchema;
use serde::Serialize;

/// What is left of one cap that covers a server, once the server's money is set aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CapLeft {
    /// The account's name in the config, or nothing for all accounts together.
    pub account: Option<String>,
    /// The project whose own file sets this cap.
    pub project: Option<String>,
    pub span: Span,
    pub cap: Usd,
    pub left: Usd,
}

impl From<anyrig_caps::Room> for CapLeft {
    fn from(room: anyrig_caps::Room) -> Self {
        Self {
            account: room.account,
            project: room.project,
            span: room.span.into(),
            cap: room.cap,
            left: room.left,
        }
    }
}

/// A fact's name and what it says.
pub(crate) type Line = (&'static str, String);

/// How a cap is said: as a sentence, or short enough for a line of a small window.
pub(crate) type Say = fn(&CapLeft) -> String;

/// What is left of each cap, as facts under one name.
pub(crate) fn caps(caps: &[CapLeft], say: Say) -> impl Iterator<Item = Line> {
    let name = |at| if at == 0 { "Left after it" } else { "" };
    caps.iter()
        .enumerate()
        .map(move |(at, cap)| (name(at), say(cap)))
}

impl CapLeft {
    /// Such as "$19.28 of $20.00 for the last 24 hours, over all accounts together".
    pub(crate) fn text(&self) -> String {
        let span = match self.span {
            Span::Day => "the last 24 hours",
            Span::Month => "this month",
        };
        let whose = match (&self.project, &self.account) {
            (Some(name), _) => format!("for project {name}"),
            (None, Some(name)) => format!("on account {name}"),
            (None, None) => "over all accounts together".to_owned(),
        };
        format!("{} of {} for {span}, {whose}", left(self.left), self.cap)
    }
    /// Such as "$19.28 of $20.00, last 24 hours, all accounts".
    pub(crate) fn short(&self) -> String {
        let covers = covers(self.account.as_deref(), self.project.as_deref(), self.span);
        format!("{} of {}, {covers}", left(self.left), self.cap)
    }
}

/// What a cap covers, such as "last 24 hours, all accounts".
pub fn covers(account: Option<&str>, project: Option<&str>, span: Span) -> String {
    let span = match span {
        Span::Day => "last 24 hours",
        Span::Month => "this month",
    };
    let whose = match (project, account) {
        (Some(name), _) => format!("project {name}"),
        (None, Some(name)) => format!("account {name}"),
        (None, None) => "all accounts".to_owned(),
    };
    format!("{span}, {whose}")
}
