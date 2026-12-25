//! Locks between anyrig programs on this computer. The system frees a lock when its holder dies, so a
//! free lock proves that nobody is at work any more.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    time::{Duration, Instant},
};

use anyrig_types::cause::{Cause, Refusal};

use crate::files::{FILE_MODE, refusal};

/// How often a lock is tried again.
const BETWEEN_TRIES: Duration = Duration::from_millis(50);
/// What stands in the file of a lock that is held for a look and for no work.
const LOOK: &str = "look";
/// The longest time that a look has to say so once it holds the lock.
const SAYS_SO: Duration = Duration::from_millis(200);

/// Held until it is dropped. The file stays: removing it would let two programs hold one lock each.
#[derive(Debug)]
pub struct Lock {
    file: File,
    is_look: bool,
}

impl Drop for Lock {
    /// Frees the lock itself and does not leave that to closing the file: a program that is being started
    /// at this moment holds a copy of every open file until it runs, and would keep the lock with it.
    fn drop(&mut self) {
        if self.is_look {
            let _ = self.file.set_len(0);
        }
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
            Ok(()) => Ok(Some(Self {
                file,
                is_look: false,
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(refusal(path, "locked", &e)),
        }
    }

    /// Whether somebody holds it now. It makes no file, so whoever only looks changes nothing. Any number may ask
    /// at the same moment, and none takes another for a holder.
    pub fn is_held(path: &Path) -> Result<bool, Refusal> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(refusal(path, "opened", &e)),
        };
        match file.try_lock_shared() {
            Ok(()) => {
                // Freed by itself and not by closing the file, for the reason that `Drop` gives.
                let _ = file.unlock();
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(e)) => Err(refusal(path, "locked", &e)),
        }
    }

    /// Takes the lock to look at something and to clean it up. Whoever has work to do there waits for it, in
    /// [`Self::after_a_look`], because a service does this again and again and a person did not ask for it.
    pub fn try_take_to_look(path: &Path) -> Result<Option<Self>, Refusal> {
        let Some(mut lock) = Self::try_take(path)? else {
            return Ok(None);
        };
        lock.is_look = true;
        lock.file
            .set_len(0)
            .and_then(|()| lock.file.write_all(LOOK.as_bytes()))
            .map_err(|e| refusal(path, "written", &e))?;
        Ok(Some(lock))
    }

    /// Takes the lock, and waits up to `most` while it is held only for a look. Nothing when somebody is at
    /// work with it. What a killed look left in the file says nothing, because its lock is free.
    pub async fn after_a_look(path: &Path, most: Duration) -> Result<Option<Self>, Refusal> {
        let start = Instant::now();
        loop {
            if let Some(lock) = Self::try_take(path)? {
                return Ok(Some(lock));
            }
            let is_look = fs::read_to_string(path).is_ok_and(|text| text == LOOK);
            if start.elapsed() >= if is_look { most } else { SAYS_SO } {
                return Ok(None);
            }
            tokio::time::sleep(BETWEEN_TRIES).await;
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
        Ok(Self {
            file,
            is_look: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{process::Command, thread};

    use super::*;

    #[tokio::test]
    async fn a_look_is_waited_for_and_work_is_not() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("one.lock");
        let most = Duration::from_secs(20);
        let work = Lock::try_take(&path).expect("it opens").expect("free");
        let began = Instant::now();
        let waited = Lock::after_a_look(&path, most).await.expect("it opens");
        assert!(waited.is_none());
        assert!(began.elapsed() < most / 2, "work is not waited for");
        drop(work);

        let look = Lock::try_take_to_look(&path).expect("it opens");
        let look = look.expect("free");
        let holder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            drop(look);
        });
        let taken = Lock::after_a_look(&path, most).await.expect("it opens");
        assert!(taken.is_some(), "it waits for the look");
        holder.join().expect("it ended");
        assert_eq!(
            fs::read(&path).expect("read"),
            b"",
            "the look took its word"
        );
    }

    #[test]
    fn asking_for_a_lock_takes_it_from_nobody_and_makes_no_file() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("one.lock");
        let is_held = || Lock::is_held(&path).expect("it opens");
        assert!(!is_held() && !path.exists(), "nobody ever had it");
        let held = Lock::try_take(&path).expect("it opens").expect("free");
        assert!(is_held() && is_held());
        drop(held);
        thread::scope(|scope| {
            let all: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| (0..200).all(|_| !is_held())))
                .collect();
            for one in all {
                assert!(
                    one.join().expect("no panic"),
                    "they take each other for a holder"
                );
            }
        });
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
