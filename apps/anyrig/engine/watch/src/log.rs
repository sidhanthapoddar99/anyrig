//! What the service did, one line each, in a file that never grows past its limit.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

use anyrig_base::home::Home;
use anyrig_types::words::clean;
use jiff::Timestamp;

/// How large the file grows before a new one is begun. The one before it is kept, and no other.
const MOST: u64 = 256 * 1024;

pub(crate) struct Log {
    path: PathBuf,
    /// The last line without its time. The same thing again says nothing new.
    last: String,
}

impl Log {
    pub(crate) fn of(home: &Home) -> Self {
        Self {
            path: home.service_log(),
            last: String::new(),
        }
    }

    /// Adds a line. A disk that takes none is no reason to stop.
    pub(crate) fn say(&mut self, now: Timestamp, text: &str) {
        if text != self.last {
            text.clone_into(&mut self.last);
            let _ = self.add(now, text);
        }
    }

    fn add(&self, now: Timestamp, text: &str) -> io::Result<()> {
        if fs::metadata(&self.path).is_ok_and(|file| file.len() >= MOST) {
            fs::rename(&self.path, self.path.with_extension("old"))?;
        }
        let line = format!("{now:.0} {}\n", clean(text));
        open(&self.path)?.write_all(line.as_bytes())
    }
}

/// The file, open for more at its end.
pub(crate) fn open(path: &PathBuf) -> io::Result<File> {
    let mut how = OpenOptions::new();
    how.create(true).append(true).mode(0o600).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_says_a_thing_once_in_a_row_and_never_grows_past_its_limit() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let mut log = Log::of(&home);
        let read = || fs::read_to_string(home.service_log()).expect("a log");
        for _ in 0..3 {
            log.say(Timestamp::UNIX_EPOCH, "all is\nwell");
        }
        assert_eq!(read().lines().count(), 1);
        assert!(read().starts_with("1970-01-01T00:00:00Z all is"));

        for number in 0..12_000 {
            log.say(
                Timestamp::UNIX_EPOCH,
                &format!("{number} {}", "x".repeat(100)),
            );
        }
        let line = 200;
        let files = fs::read_dir(home.service_log().with_file_name("")).expect("a folder");
        let sizes = files.map(|file| file.expect("a file").metadata().expect("its size").len());
        let sizes: Vec<_> = sizes.collect();
        assert_eq!(sizes.len(), 2, "the file and the one before it");
        assert!(sizes.iter().all(|size| *size <= MOST + line), "{sizes:?}");
        assert!(read().contains("11999 "), "the newest line is there");
    }
}
