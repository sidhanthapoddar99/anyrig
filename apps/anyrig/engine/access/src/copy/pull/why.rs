//! Why a pull did not succeed.

use std::path::Path;

use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};

use super::super::unpack::Bad;

pub(super) fn refused(bad: Bad, said: &str) -> Refusal {
    let broken = |why: String, fix: &str| {
        Refusal::new(
            Cause::CopyBroken,
            format!(
                "The copy broke off, and nothing of it is kept: {}",
                clean(&why)
            ),
            fix,
        )
    };
    match bad {
        Bad::Unsafe(what) => Refusal::new(
            Cause::UnsafeCopy,
            format!(
                "The server sent something that no honest copy holds, and nothing of it is kept: {}",
                clean(&what)
            ),
            "Look at the folder there with anyrig exec. If you did not make this, end the server",
        ),
        Bad::Repository(folder) => Refusal::new(
            Cause::UnsafeCopy,
            format!(
                "{} is a git repository, and nothing of it is kept: its settings could run a program on this \
                 computer",
                if folder.is_empty() {
                    "The folder on the server".to_owned()
                } else {
                    format!("{} on the server", clean(&folder))
                }
            ),
            "Pack it into one file there and pull that, such as with: git bundle create repo.bundle --all",
        ),
        Bad::TooMuch => Refusal::new(
            Cause::UnsafeCopy,
            "The server sent much more than it had said before, and nothing of it is kept",
            "Copy it when nothing writes there. If nothing did, end the server",
        ),
        Bad::Here(what) => broken(what, "Make room on this computer's disk, then pull again"),
        Bad::Cut | Bad::Failed => {
            let lines = said.lines().map(str::trim);
            // GNU's `tar` ends with a line that only says that there were lines before it.
            let mut lines = lines.filter(|line| {
                !line.is_empty() && !line.contains("exit delayed") && !line.contains("Exiting with")
            });
            let why = lines.next_back().unwrap_or("the connection ended");
            broken(
                why.to_owned(),
                "Pull again when nothing writes to these files on the server",
            )
        }
    }
}

pub(super) fn stopped() -> Refusal {
    Refusal::new(
        Cause::Stopped,
        "It was told to stop, and nothing of the copy is kept",
        "Ask again when you need it",
    )
}

pub(super) fn usage(what: String) -> Refusal {
    Refusal::new(
        Cause::Usage,
        what,
        "Name both, such as: anyrig pull demo out ./out",
    )
}

pub(super) fn in_the_way(to: &Path) -> Refusal {
    Refusal::new(
        Cause::InTheWay,
        format!(
            "{} is there already, and a pull writes over nothing",
            to.display()
        ),
        "Name a new folder here, or an empty one. A file needs a new name",
    )
}
