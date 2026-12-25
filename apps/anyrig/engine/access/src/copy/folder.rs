//! In which folder of the server a command runs: the one of the last push. It is never guessed. After a push
//! that broke off, or in a folder that is gone, nothing runs.

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    time::Duration,
};

use anyrig_base::{files, lock::Lock};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::{Copy, CopyOutcome, Record},
    words::clean,
};

use super::place::{self, NoFolder};
use crate::{Access, Host, Way};

/// How long to wait before looking again at a step that somebody else has to finish.
const AGAIN: Duration = Duration::from_millis(200);

/// Where work on a server begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Nothing was ever pushed to it, so it begins in the user's home there.
    InTheHome,
    /// Nothing was pushed to this own server, so it begins in the folder of this computer there. The first use
    /// makes it. The person's home is full of their own things, and a stray command could harm them.
    AtWork(String),
    /// In the folder of the last push.
    In(String),
}

impl Host<'_> {
    /// Where a command runs, or why none may.
    ///
    /// While another anyrig still sends files, that is the folder of the copy before, because nothing of the
    /// new one is in its place yet.
    pub async fn stands(&self) -> Result<Stands, Refusal> {
        self.settle_copies()?;
        let mut pushes = self.pushes()?.into_iter();
        let Some((last, copy)) = pushes.next() else {
            return match self.damaged_copy()? {
                None => Ok(self.work_folder().map_or(Stands::InTheHome, Stands::AtWork)),
                Some(_) => Err(cannot_tell(&self.record.name)),
            };
        };
        if self.damaged_copy()?.is_some_and(|at| at > last.created_at) {
            return Err(cannot_tell(&self.record.name));
        }
        match copy.outcome {
            Some(CopyOutcome::Whole) => return Ok(Stands::In(copy.to)),
            Some(CopyOutcome::BrokenOff) => return Err(broken(&self.record.name, &copy)),
            None if copy.ended_at.is_none() => {
                let before = pushes.find(|(_, copy)| copy.outcome == Some(CopyOutcome::Whole));
                return match before {
                    Some((_, before)) => Ok(Stands::In(before.to)),
                    None => Err(Refusal::new(
                        Cause::Busy,
                        format!(
                            "The first copy to {} is still on its way",
                            clean(&self.record.name)
                        ),
                        "Wait for it. To run a command somewhere else, name the folder with --cwd",
                    )),
                };
            }
            Some(CopyOutcome::NotKnown) | None => {}
        }
        if self.has_arrived(&last, &copy, None).await? {
            Ok(Stands::In(copy.to))
        } else {
            Err(broken(&self.record.name, &copy))
        }
    }

    /// Asks the server whether a push that nobody has seen end is whole there, and writes the answer down.
    /// A push that asks has the `turn` itself.
    pub(crate) async fn has_arrived(
        &self,
        record: &Record,
        copy: &Copy,
        turn: Option<&Lock>,
    ) -> Result<bool, Refusal> {
        let access = self.access().await?;
        let is_whole = loop {
            let said = access
                .step(&place::has_arrived(&copy.to, &record.id))
                .await?;
            let word = String::from_utf8_lossy(&said.out).trim().to_owned();
            match (word.as_str(), word.strip_prefix("moving ")) {
                (_, Some(beside)) => access.settle_moving(&copy.to, beside, turn).await?,
                ("yes", _) => break true,
                ("no", _) => break false,
                _ => return Err(no_folder(&copy.to, &NoFolder::Strange)),
            }
        };
        let outcome = if is_whole {
            CopyOutcome::Whole
        } else {
            CopyOutcome::BrokenOff
        };
        self.close_copy(&mut record.clone(), outcome, None)?;
        Ok(is_whole)
    }

    /// The folder of the last push, also of one that broke off. One that is still on its way counts only when
    /// there is no other. On an own server without any it is the folder of this computer.
    pub(crate) fn last_folder(&self) -> Result<Option<String>, Refusal> {
        let pushes = self.pushes()?;
        let ended = pushes.iter().find(|(_, copy)| copy.outcome.is_some());
        let last = ended.or(pushes.first()).map(|(_, copy)| copy.to.clone());
        Ok(last.or_else(|| self.work_folder()))
    }
}

impl Access {
    /// Waits until the files of a push are in their place. When nobody is at work on that any more, it is
    /// finished from here, by the one whose turn it is.
    pub(crate) async fn settle_moving(
        &self,
        folder: &str,
        beside: &str,
        turn: Option<&Lock>,
    ) -> Result<(), Refusal> {
        loop {
            let said = self.step(&place::wait(beside)).await?;
            if said.out.starts_with(b"placed") {
                return Ok(());
            }
            let own = match turn {
                Some(_) => None,
                None => Lock::try_take(&self.turn_lock(folder)?)?,
            };
            if turn.is_some() || own.is_some() {
                let said = self.step(&place::finish(beside)).await?;
                match said.out.as_slice() {
                    [b'p', b'l', b'a', b'c', b'e', b'd', ..] => return Ok(()),
                    [b'b', b'u', b's', b'y', ..] => {}
                    _ => return Err(stuck(folder, &said.err)),
                }
            }
            // Whoever has the turn finishes it.
            tokio::time::sleep(AGAIN).await;
        }
    }

    /// The turn to change this folder. Only this computer has the server's key, so a lock here is enough. It
    /// also says whether somebody else had it until now.
    pub(crate) async fn turn(&self, folder: &str) -> Result<(Lock, bool), Refusal> {
        let path = self.turn_lock(folder)?;
        if let Some(lock) = Lock::try_take(&path)? {
            return Ok((lock, false));
        }
        loop {
            if let Some(lock) = Lock::wait_for(&path, Duration::from_hours(1)).await? {
                return Ok((lock, true));
            }
        }
    }

    /// Two folders may share one by chance, and then they only wait for each other.
    fn turn_lock(&self, folder: &str) -> Result<PathBuf, Refusal> {
        // A machine that no ssh reaches has no keys, so nothing has made its folder yet. It goes with the server.
        if matches!(self.way, Way::Link(_)) {
            files::private_folder(&self.folder)?;
        }
        let number = folder.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
            (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Ok(self.folder.join(format!("push-{number:016x}.lock")))
    }
}

pub(crate) fn begins_anywhere(path: &OsStr) -> bool {
    matches!(path.as_bytes(), [b'/', ..] | b"~" | [b'~', b'/', ..])
}

/// A path on the server as somebody named it. Without `/` or `~` in front it begins in the folder of the last
/// push, and in the home when nothing was ever pushed.
pub(crate) fn from_the_last(path: &OsStr, last: Option<&str>) -> OsString {
    match last {
        Some(last) if !begins_anywhere(path) => {
            let mut whole = OsString::from(last.trim_end_matches('/'));
            whole.push("/");
            whole.push(path);
            whole
        }
        _ => path.to_owned(),
    }
}

fn cannot_tell(name: &str) -> Refusal {
    Refusal::new(
        Cause::RecordDamaged,
        format!(
            "The record of a copy cannot be read, so nobody can tell which files are on {} now",
            clean(name)
        ),
        "Push the files again. To run a command somewhere else, name the folder with --cwd",
    )
}

fn broken(name: &str, copy: &Copy) -> Refusal {
    Refusal::new(
        Cause::CopyBroken,
        format!(
            "The last copy to {} broke off, so {} may not hold the files that you mean",
            clean(name),
            clean(&copy.to)
        ),
        format!(
            "Push again: anyrig push {} {} {}. To run a command anyway, name the folder with --cwd",
            clean(name),
            clean(&copy.from),
            clean(&copy.to)
        ),
    )
}

pub(crate) fn stuck(folder: &str, said: &str) -> Refusal {
    let said = said.trim();
    let why = said.lines().last().unwrap_or("it gave no reason");
    Refusal::new(
        Cause::CopyBroken,
        format!(
            "All files have arrived on the server, and they cannot be put into {}: {}",
            clean(folder),
            clean(why)
        ),
        "Look at it there with anyrig exec. The next command or push goes on where it stopped",
    )
}

/// The refusal for a folder that no push can use.
pub(crate) fn no_folder(folder: &str, why: &NoFolder) -> Refusal {
    let folder = clean(folder);
    let (cause, what, fix) = match why {
        NoFolder::AFile => (
            Cause::InTheWay,
            format!("On the way to {folder} stands a file, or a link that leads nowhere"),
            "Name another folder",
        ),
        NoFolder::Odd => (
            Cause::Usage,
            format!("{folder} goes up from a folder that is not on the server"),
            "Name the folder without `..`",
        ),
        NoFolder::Closed => (
            Cause::NoFolder,
            format!("The server's user may not open {folder}, or may not write there"),
            "Name a folder that belongs to the server's user",
        ),
        NoFolder::Moving { .. } => (
            Cause::Busy,
            format!("Files are being put into {folder}"),
            "Try again in a moment. The next push or command finishes what stopped halfway",
        ),
        NoFolder::Strange => (
            Cause::CannotTell,
            format!(
                "The server's answer about {folder} makes no sense, or its real name is no text"
            ),
            "Name another folder",
        ),
    };
    Refusal::new(cause, what, fix)
}
