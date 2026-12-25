//! Why a push did not succeed.

use std::fmt::Write as _;

use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};

use super::super::{
    pack::Broken,
    pick::{Entry, shown},
};

/// How many names a refusal gives.
const NAMES: usize = 5;

/// How far the writer came.
pub(super) struct Written {
    pub(super) broken: Option<Broken>,
    /// Whether the last entry may be out. Then only the server knows whether the copy is whole.
    pub(super) may_be_whole: bool,
}

/// What is left of a session that took in a stream.
pub(super) struct Answer<'a> {
    pub(super) word: &'a str,
    pub(super) err: &'a str,
    pub(super) ssh: &'a str,
    pub(super) has_stopped: bool,
}

impl Answer<'_> {
    /// Why not all of it arrived. What went wrong here comes first, because the server only sees the end of
    /// the stream.
    pub(super) fn cut(&self, written: &Written) -> Refusal {
        if let Some(Broken::Here(what)) = &written.broken {
            return Refusal::new(
                Cause::CopyBroken,
                format!(
                    "The copy broke off, and the last whole one is still in use: {}",
                    clean(what)
                ),
                "Push again when nothing writes to these files",
            );
        }
        if self.has_stopped {
            return Refusal::new(
                Cause::Stopped,
                "It was told to stop. Nothing of the copy is used, and the last whole one is still there",
                "Push again before the next command runs there",
            );
        }
        let last = |text: &str| {
            let mut lines = text.lines().map(str::trim);
            lines.rfind(|line| !line.is_empty()).map(clean)
        };
        let why = last(self.err).or_else(|| last(self.ssh));
        Refusal::new(
            Cause::CopyBroken,
            format!(
                "The copy broke off, and the last whole one is still in use: {}",
                why.as_deref().unwrap_or("the connection ended")
            ),
            "Look at the server's free space with anyrig exec and `df -h`, then push again",
        )
    }
}

pub(super) fn nothing_copied() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was told to stop, and nothing was copied",
        "Ask again when you need it",
    )
}

pub(super) fn changed(to: &str) -> Refusal {
    Refusal::new(
        Cause::Busy,
        format!(
            "Something else has changed {} on the server meanwhile, so nothing of the copy is used",
            clean(to)
        ),
        "Push again",
    )
}

/// The refusal for what the check on the server has found. Each line has a word and the number of an entry.
pub(super) fn in_the_way(entries: &[Entry], to: &str, found: &str) -> Refusal {
    let lines = found.lines().filter_map(|line| line.split_once(' '));
    let all: Vec<_> = lines
        .filter_map(|(word, at)| Some((word, entries.get(at.trim().parse::<usize>().ok()?)?)))
        .collect();
    let is_for_good = all.iter().any(|(word, _)| *word != "soft");
    let named = all
        .iter()
        .filter(|(word, _)| !is_for_good || *word != "soft");
    let named: Vec<_> = named.map(|(_, entry)| clean(&shown(&entry.path))).collect();
    let mut names = named[..named.len().min(NAMES)].join(", ");
    if named.len() > NAMES {
        let _ = write!(names, " and {} more", named.len() - NAMES);
    }
    let to = clean(to);
    if is_for_good {
        return Refusal::new(
            Cause::InTheWay,
            format!(
                "Nothing was changed in {to}, because a folder there would have to make room, or is closed: \
                 {names}"
            ),
            "Look at it there with anyrig exec, and move it away",
        );
    }
    Refusal::new(
        Cause::InTheWay,
        format!("Nothing was changed in {to}, because no push has put these there: {names}"),
        "Move them away on the server, or give --overwrite to write over them",
    )
}
