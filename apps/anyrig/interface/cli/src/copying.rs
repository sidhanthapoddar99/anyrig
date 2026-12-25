//! What `anyrig push` and `anyrig pull` share: the line that says how far a copy is, being told to stop, and
//! the names of what was left out.

use std::{
    cell::{Cell, RefCell},
    fmt::Write as _,
    io::{self, IsTerminal, Write},
    sync::Arc,
    time::{Duration, Instant},
};

use anyrig_access::{LeftOut, Progress, Why};
use anyrig_base::stop::Asked;
use anyrig_types::{
    cause::Refusal,
    words::{bytes, clean, count},
};
use tokio::time::{MissedTickBehavior, interval};

use crate::{output::Output, signals};

/// A copy that takes no longer than this says nothing while it goes on.
const SHORT: Duration = Duration::from_secs(1);
const BETWEEN: Duration = Duration::from_millis(200);
/// How many names a person gets. A program gets all of them.
const NAMES: usize = 20;
/// Back to the beginning of the line, and nothing on it any more.
const CLEAR: &str = "\r\x1b[K";

/// Follows a copy to its end. A person at a terminal sees how far it is, and Ctrl+C breaks it off.
pub(crate) async fn follow<T>(
    copy: impl Future<Output = Result<T, Refusal>>,
    progress: &Arc<Progress>,
    asked: &Arc<Asked>,
    output: Output,
) -> Result<T, Refusal> {
    let has_a_reader = !output.json && io::stderr().is_terminal();
    let told = asked.clone();
    signals::watch(output, move || {
        if told.ask() == 1 && has_a_reader {
            let _ = write!(io::stderr(), "{CLEAR}");
            output.note("breaking the copy off. Press Ctrl+C again to stop at once");
        }
        None
    })?;
    let line = Line::default();
    line.begins(progress);
    let copied = line.shows(copy, asked, has_a_reader).await;
    line.ends(asked);
    copied
}

/// The one line that says how far a copy is. It goes when the copy is over.
#[derive(Default)]
pub(crate) struct Line {
    copy: RefCell<Option<(Arc<Progress>, Instant)>>,
    is_there: Cell<bool>,
}

impl Line {
    /// From now on it is about this copy.
    pub(crate) fn begins(&self, progress: &Arc<Progress>) {
        self.copy.replace(Some((progress.clone(), Instant::now())));
    }

    /// The copy is over, and something else may be said.
    pub(crate) fn ends(&self, asked: &Asked) {
        self.copy.take();
        if self.is_there.take() && asked.times() == 0 {
            let _ = write!(io::stderr(), "{CLEAR}");
        }
    }

    /// Brings the line up to date while this work goes on.
    pub(crate) async fn shows<T>(
        &self,
        work: impl Future<Output = T>,
        asked: &Asked,
        has_a_reader: bool,
    ) -> T {
        let mut ticks = interval(BETWEEN);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut work = std::pin::pin!(work);
        loop {
            tokio::select! {
                done = &mut work => return done,
                _ = ticks.tick(), if has_a_reader && asked.times() == 0 => self.draws(),
            }
        }
    }

    fn draws(&self) {
        let copy = self.copy.borrow();
        let Some((progress, _)) = copy.as_ref().filter(|(_, since)| since.elapsed() >= SHORT)
        else {
            return;
        };
        self.is_there.set(true);
        let _ = write!(io::stderr(), "{CLEAR}anyrig: {}", line(progress.now()));
        let _ = io::stderr().flush();
    }
}

fn line((files, now, all): (u64, u64, u64)) -> String {
    let files = count(usize::try_from(files).unwrap_or(usize::MAX), "file");
    // The server may have more by now than it had said before.
    if all > 0 && now >= all {
        return format!(
            "{} in {files} copied, and the last step is under way",
            bytes(now)
        );
    }
    format!("{} of {} copied, {files}", bytes(now), bytes(all.max(now)))
}

/// How many files, and how much they hold.
pub(crate) fn size(files: u64, all: u64) -> String {
    let files = count(usize::try_from(files).unwrap_or(usize::MAX), "file");
    format!("{files} with {}", bytes(all))
}

/// What was not copied, by its name and with the reason.
pub(crate) fn left_out(all: &[LeftOut]) -> String {
    let mut text = String::new();
    for one in all.iter().take(NAMES) {
        let why = match one.why {
            Why::Secrets => "it may hold secrets",
            Why::EmptySubmodule => "a submodule that is not checked out here",
            Why::NoFile => "no file, link or folder",
            Why::OwnName => "anyrig keeps its own list under this name",
            Why::LinkOutside => "a link that leads out of the folder",
            Why::Git => "git's own settings, which could run a program here",
        };
        let _ = writeln!(text, "Left out: {}, {why}", clean(&one.path));
    }
    if all.len() > NAMES {
        let _ = writeln!(
            text,
            "Left out: {} more. With --json the answer names them all",
            all.len() - NAMES
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_reads_what_was_left_out() {
        let one = |at: usize| LeftOut {
            path: format!("{at}/\u{1b}[2J.env"),
            why: Why::Secrets,
        };
        let all: Vec<_> = (0..25).map(one).collect();
        let text = left_out(&all);
        assert_eq!(text.lines().count(), 21);
        assert!(text.contains("Left out: 5 more"), "{text}");
        assert!(!text.contains('\u{1b}'), "a name moves no cursor");
        assert_eq!(left_out(&[]), "");
    }

    #[test]
    fn the_line_says_how_far_it_is() {
        assert_eq!(line((1, 500, 2000)), "500 B of 2.0 kB copied, 1 file");
        assert!(line((3, 2000, 2000)).contains("the last step"));
        // Nobody has said yet how much it is.
        assert_eq!(line((0, 0, 0)), "0 B of 0 B copied, 0 files");
    }
}
