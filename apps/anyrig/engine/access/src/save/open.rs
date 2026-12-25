//! Opening a save on this computer, once its objects were fetched. It was made on a server, so nothing of it is
//! believed: each piece has to have its SHA-256, and anyrig unpacks it itself.

use std::{
    fs::{self, File},
    io::{self, BufReader, Cursor, Read},
    path::Path,
    sync::atomic::AtomicBool,
};

use anyrig_base::files;
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use rustix::fs::{Mode, OFlags, open};

use super::object;
use crate::{
    LeftOut, Progress,
    background::hash_of,
    copy::{Bad, Most, Unpack},
};

/// The first line of a mark, and its last one.
const FIRST: &str = "anyrig-save 1";
const LAST: &str = "end";
/// No entry of a `tar` is smaller.
const ENTRY: u64 = 512;
/// Stands behind the stream, where a server says how its `tar` ended. Here all pieces were compared before.
const WHOLE: &str = "whole ";

/// What the mark of a whole save says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Mark {
    number: u64,
    /// The SHA-256 of each piece, in their order.
    pieces: Vec<String>,
}

/// What came out of a save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub number: u64,
    pub files: u64,
    pub bytes: u64,
    pub left_out: Vec<LeftOut>,
}

impl Mark {
    /// Nothing for one of a save that only began, or that somebody else has written.
    fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(FIRST) || text.lines().next_back() != Some(LAST) {
            return None;
        }
        let mut mark = Self {
            number: 0,
            pieces: Vec::new(),
        };
        for line in lines {
            let mut words = line.split(' ');
            match (words.next(), words.next()) {
                (Some("number"), Some(number)) => mark.number = number.parse().ok()?,
                (Some("piece"), Some(sum)) => mark.pieces.push(sum.to_owned()),
                _ => {}
            }
        }
        (mark.number > 0).then_some(mark)
    }
}

/// Unpacks the save whose objects lie in `folder`, each under its last name, into the new folder `to`. Nothing is left
/// there when it is not whole.
pub fn open_save(
    folder: &Path,
    to: &Path,
    progress: &Progress,
    stop: &AtomicBool,
) -> Result<Opened, Refusal> {
    let mark = folder.join(object(None));
    // It has a line of 80 letters for each piece, and there are fewer than ten thousand of them.
    let text = files::read_unknown(&mark, 1024 * 1024).ok().flatten();
    let text = text.map(|text| String::from_utf8_lossy(&text).into_owned());
    let mark = text.as_deref().and_then(Mark::read);
    let mark = mark.ok_or_else(|| broken("it was never finished, or its mark cannot be read"))?;
    let mut bytes = 0;
    let mut stream: Box<dyn Read> = Box::new(io::empty());
    for (number, sum) in (1..).zip(&mark.pieces) {
        let piece = folder.join(object(Some(number)));
        if !piece.is_file() || hash_of(&piece)? != *sum {
            return Err(broken("a piece of it is not the one that was sent"));
        }
        let file = File::open(&piece).map_err(|e| files::refusal(&piece, "read", &e))?;
        bytes += file.metadata().map_or(0, |its| its.len());
        stream = Box::new(stream.chain(file));
    }
    fs::create_dir(to).map_err(|e| files::refusal(to, "made", &e))?;
    let done = unpack(stream, bytes, to, progress, stop);
    if done.is_err() {
        // What is left of it is a folder that no record names as a save.
        let _ = fs::remove_dir_all(to);
    }
    let got = done?;
    Ok(Opened {
        number: mark.number,
        files: got.files,
        bytes: got.bytes,
        left_out: got.left_out,
    })
}

fn unpack(
    stream: impl Read,
    bytes: u64,
    to: &Path,
    progress: &Progress,
    stop: &AtomicBool,
) -> Result<crate::copy::Got, Refusal> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = open(to, flags, Mode::empty());
    let unpack = Unpack {
        root: root.map_err(|e| files::refusal(to, "opened", &e.into()))?,
        only: None,
        is_save: false,
        secret: WHOLE.to_owned(),
        most: Most {
            bytes,
            entries: bytes / ENTRY + 1,
        },
        progress,
        stop,
    };
    let end = Cursor::new(format!("{WHOLE}0"));
    let got = unpack.run(BufReader::new(stream.chain(end)));
    got.map_err(|bad| match bad {
        Bad::Unsafe(what) | Bad::Repository(what) => Refusal::new(
            Cause::UnsafeCopy,
            format!(
                "The save holds something that no honest copy holds, and nothing of it is kept: {}",
                clean(&what)
            ),
            "It was made on a server that somebody else may have got into. Look at the job: anyrig jobs show",
        ),
        Bad::Here(what) => Refusal::new(
            Cause::CopyBroken,
            format!("The save could not be written here: {}", clean(&what)),
            "Make room on this computer's disk, then try again",
        ),
        Bad::TooMuch | Bad::Cut | Bad::Failed => broken("it ends in the middle"),
    })
}

fn broken(why: &str) -> Refusal {
    Refusal::new(
        Cause::CopyBroken,
        format!("The save cannot be used: {why}"),
        "Try again when no newer save is just being made, or take another one: anyrig jobs saves",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    /// `save.sh` writes a short mark before the first piece and the long one after the last. A save whose server went in
    /// between has the short one.
    #[test]
    fn only_a_finished_mark_counts() {
        let whole =
            format!("anyrig-save 1\nnumber 7\nmade 1\nbytes 4\nstate whole\npiece {SUM} 4\nend\n");
        let mark = Mark::read(&whole).expect("a mark");
        assert_eq!(
            (mark.number, mark.pieces.as_slice()),
            (7, &[SUM.to_owned()][..])
        );
        assert_eq!(Mark::read("anyrig-save 1\nbegun 7\n"), None);
        assert_eq!(Mark::read(whole.trim_end_matches("end\n")), None);
        assert_eq!(Mark::read(""), None);
    }

    /// A piece that was changed in the bucket, or that belongs to the next save, never reaches a folder of the person.
    #[test]
    fn a_save_is_opened_only_when_every_piece_is_the_one_that_was_sent() {
        let folder = tempfile::tempdir().expect("a folder");
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir(&from).expect("a folder");
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(4);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "./out/step", &b"1234"[..])
            .expect("an entry");
        let tar = tar.into_inner().expect("a tar");
        let (first, second) = tar.split_at(700);
        fs::write(from.join("0001"), first).expect("written");
        fs::write(from.join("0002"), second).expect("written");
        let sum = |name: &str| hash_of(&from.join(name)).expect("a sum");
        let mark = format!(
            "anyrig-save 1\nnumber 3\npiece {} 700\npiece {} 1\nend\n",
            sum("0001"),
            sum("0002")
        );
        fs::write(from.join("whole"), &mark).expect("written");
        let (progress, stop) = (Progress::default(), AtomicBool::new(false));
        let opened = open_save(&from, &to, &progress, &stop).expect("opened");
        assert_eq!((opened.number, opened.files), (3, 1));
        let step = fs::read(to.join("out/step")).expect("a file");
        assert_eq!(step, b"1234");
        let again = folder.path().join("again");
        fs::write(from.join("0002"), "other").expect("written");
        let why = open_save(&from, &again, &progress, &stop).expect_err("refused");
        assert_eq!(why.cause, Cause::CopyBroken);
        assert!(!again.exists());
    }

    /// Whoever can write into the bucket can write a mark that fits. A name in there leads nowhere else.
    #[test]
    fn nothing_in_a_save_gets_out_of_its_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir(&from).expect("a folder");
        for name in ["../stolen", "a/../../stolen"] {
            let mut header = tar::Header::new_gnu();
            // Past the check of the library, which refuses to write such a name.
            header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            header.set_size(4);
            header.set_mode(0o644);
            header.set_cksum();
            let mut tar = tar::Builder::new(Vec::new());
            tar.append(&header, &b"1234"[..]).expect("an entry");
            let tar = tar.into_inner().expect("a tar");
            fs::write(from.join("0001"), &tar).expect("written");
            let sum = hash_of(&from.join("0001")).expect("a sum");
            let mark = format!("anyrig-save 1\nnumber 3\npiece {sum} {}\nend\n", tar.len());
            fs::write(from.join("whole"), mark).expect("written");
            let (progress, stop) = (Progress::default(), AtomicBool::new(false));
            assert!(open_save(&from, &to, &progress, &stop).is_err(), "{name}");
            assert!(!folder.path().join("stolen").exists() && !to.exists());
        }
    }
}
