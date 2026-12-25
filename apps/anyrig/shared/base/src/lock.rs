//! Locks between anyrig programs on this computer. The system frees a lock when its holder dies, so a
//! free lock proves that nobody is at work any more.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    time::{Duration, Instant},
};

use anyrig_types::cause::{Cause, Refusal};

use crate::files::{FILE_MODE, refusal};

/// How often a lock is tried again.
const BETWEEN_TRIES: Duration = Duration::from_millis(50);

/// Held until it is dropped. The file stays: removing it would let two programs hold one lock each.
#[derive(Debug)]
pub struct Lock {
    file: File,
}

impl Drop for Lock {
    /// Frees the lock itself and does not leave that to closing the file: a program that is being started
    /// at this moment holds a copy of every open file until it runs, and would keep the lock with it.
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl Lock {
    fn open(path: &Path) -> Result<File, Refusal> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(FILE_MODE)
            .open(path)
            .map_err(|e| refusal(path, "opened", &e))
    }

    /// Takes the lock, or says that somebody holds it.
    pub fn try_take(path: &Path) -> Result<Option<Self>, Refusal> {
        let file = Self::open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(refusal(path, "locked", &e)),
        }
    }

    /// Whether somebody holds it now. It makes no file, so whoever only looks changes nothing.
    pub fn is_held(path: &Path) -> Result<bool, Refusal> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(refusal(path, "opened", &e)),
        };
        match file.try_lock_shared() {
            Ok(()) => {
                drop(Self { file });
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(e)) => Err(refusal(path, "locked", &e)),
        }
    }

    /// Takes the lock, or refuses with what the holder is probably doing.
    pub fn take_or_refuse(path: &Path, doing: &str) -> Result<Self, Refusal> {
        Self::try_take(path)?.ok_or_else(|| {
            Refusal::new(
                Cause::Busy,
                format!("Another anyrig is {doing}"),
                "Wait for it to finish, then try again",
            )
        })
    }

    /// Waits for the lock, but not longer than `most`. It waits in real time, whatever clock the caller
    /// has, because another program is at work meanwhile.
    pub async fn wait_for(path: &Path, most: Duration) -> Result<Option<Self>, Refusal> {
        let start = Instant::now();
        loop {
            let lock = Self::try_take(path)?;
            if lock.is_some() || start.elapsed() >= most {
                return Ok(lock);
            }
            tokio::time::sleep(BETWEEN_TRIES).await;
        }
    }

    /// Waits for the lock. Only for work that takes a moment, such as making the home.
    pub fn wait(path: &Path) -> Result<Self, Refusal> {
        let file = Self::open(path)?;
        file.lock().map_err(|e| refusal(path, "locked", &e))?;
        Ok(Self { file })
    }
}

#[cfg(test)]
mod tests {
    use std::{process::Command, thread};

    use super::*;

    #[test]
    fn asking_for_a_lock_takes_none_and_makes_no_file() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("one.lock");
        assert_eq!(Lock::is_held(&path), Ok(false));
        assert!(!path.exists());
        let lock = Lock::try_take(&path).expect("it opens");
        assert_eq!(Lock::is_held(&path), Ok(true));
        drop(lock);
        assert_eq!(Lock::is_held(&path), Ok(false));
    }

    #[test]
    fn a_dropped_lock_is_free_while_other_programs_start() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("one.lock");
        thread::scope(|scope| {
            for _ in 0..4 {
                scope
                    .spawn(|| (0..40).for_each(|_| assert!(Command::new("true").status().is_ok())));
            }
            for _ in 0..4000 {
                let lock = Lock::try_take(&path)
                    .expect("it opens")
                    .expect("nobody else takes it");
                assert!(
                    Lock::try_take(&path).expect("it opens").is_none(),
                    "one holder at a time"
                );
                drop(lock);
            }
        });
    }
}
