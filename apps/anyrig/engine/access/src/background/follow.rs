//! Bringing the output of a job here. The place in it is the number of bytes that are here, and nothing else, so
//! a broken connection can neither repeat nor lose one.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use anyrig_base::{files, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::bytes,
};
use rustix::fs::fstatvfs;
use sha2::{Digest, Sha256};

use super::THERE;
use crate::{Host, script, session::Sink};

const FOLLOW: &str = include_str!("follow.sh");
/// How often the free space here is looked at again, in bytes that were written.
const LOOK_AGAIN: u64 = 32 * 1024 * 1024;

/// What to bring here.
#[derive(Clone, Copy, Debug)]
pub struct Following<'f> {
    pub job: &'f RecordId,
    /// The two files here. They are only ever added to.
    pub out: &'f Path,
    pub err: &'f Path,
    /// The most that is kept of each stream.
    pub most: u64,
    /// How much stays free on the disk here.
    pub leaves_free: u64,
    /// Whether to stay until the job has ended. Otherwise it brings what is there now.
    pub waits: bool,
}

/// How far the two files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Followed {
    pub out: u64,
    pub err: u64,
    pub why: Step,
}

/// Why following came to an end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// All that was there is here, or the most that is kept.
    Done,
    /// It was told to stop looking. The job knows nothing of that.
    Stopped,
    /// This computer has no room for more of it.
    NoRoom(String),
}

/// Takes the bytes of one stream, up to a limit of this computer's own. A server that sends more breaks its
/// word, and then nothing more is taken.
struct Keep {
    file: File,
    at: Arc<AtomicU64>,
    most: u64,
    leaves_free: u64,
    since_look: u64,
    failed: Arc<Mutex<Option<String>>>,
}

impl Keep {
    fn check(&mut self, count: u64) -> io::Result<()> {
        if self.at.load(Ordering::Relaxed) + count > self.most {
            return Err(io::Error::other(
                "the server sent more than it was asked for",
            ));
        }
        self.since_look += count;
        if self.since_look >= LOOK_AGAIN {
            self.since_look = 0;
            if free(&self.file)? < self.leaves_free {
                return Err(io::Error::other(format!(
                    "less than {} are free on the disk here",
                    bytes(self.leaves_free)
                )));
            }
        }
        Ok(())
    }
}

impl Write for Keep {
    fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
        let written = self
            .check(piece.len() as u64)
            .and_then(|()| self.file.write_all(piece));
        if let Err(e) = written {
            let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            failed.get_or_insert(e.to_string());
            return Err(e);
        }
        self.at.fetch_add(piece.len() as u64, Ordering::Relaxed);
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn free(file: &File) -> io::Result<u64> {
    let disk = fstatvfs(file)?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

fn open(path: &Path) -> Result<(File, u64), Refusal> {
    let cannot = |e: io::Error| files::refusal(path, "opened", &e);
    let mut options = OpenOptions::new();
    let options = options.append(true).create(true).mode(files::FILE_MODE);
    let file = options.open(path).map_err(cannot)?;
    let length = file.metadata().map_err(cannot)?.len();
    Ok((file, length))
}

impl Host<'_> {
    /// Adds to the two files what the job has printed since. Whoever calls this holds the lock of the output,
    /// because two writers would write every byte twice. A broken connection is a refusal, and calling again
    /// goes on where it stopped.
    pub async fn follow_job(
        &self,
        following: &Following<'_>,
        asked: &Asked,
    ) -> Result<Followed, Refusal> {
        self.end()?;
        let failed = Arc::new(Mutex::new(None));
        let begin = |path: &Path| -> Result<(Keep, Arc<AtomicU64>, u64), Refusal> {
            let (file, length) = open(path)?;
            let room = free(&file).map_err(|e| files::refusal(path, "checked", &e))?;
            let room = room.saturating_sub(following.leaves_free);
            let at = Arc::new(AtomicU64::new(length));
            let most = following.most.min(length.saturating_add(room)).max(length);
            let keep = Keep {
                file,
                at: at.clone(),
                most,
                leaves_free: following.leaves_free,
                since_look: 0,
                failed: failed.clone(),
            };
            Ok((keep, at, most))
        };
        let (out, at_out, most_out) = begin(following.out)?;
        let (err, at_err, most_err) = begin(following.err)?;
        let has_less_room = most_out.min(most_err) < following.most;
        let words = [
            script::word(following.job.as_str()),
            at_out.load(Ordering::Relaxed).to_string(),
            at_err.load(Ordering::Relaxed).to_string(),
            most_out.to_string(),
            most_err.to_string(),
            u8::from(following.waits).to_string(),
        ];
        let body = format!("{THERE}\nset -- {}\n{FOLLOW}", words.join(" "));
        let access = self.access().await?;
        let mut session = access.begin_step(&body).await?;
        let sink = |keep: Keep| Sink {
            file: None,
            also: Some(Box::new(keep)),
        };
        session.go(None, sink(out), sink(err));
        let is_whole = tokio::select! {
            is_whole = session.ends() => is_whole,
            () = asked.reaches(1) => {
                drop(session);
                return Ok(followed(&at_out, &at_err, Step::Stopped));
            }
        };
        let why = failed.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(why) = why {
            return Ok(followed(&at_out, &at_err, Step::NoRoom(why)));
        }
        if !is_whole {
            return Err(lost(&access.why(&session.said()), following.job));
        }
        let is_full = |at: &AtomicU64, most| has_less_room && at.load(Ordering::Relaxed) >= most;
        let step = if is_full(&at_out, most_out) || is_full(&at_err, most_err) {
            Step::NoRoom(format!(
                "less than {} are free on the disk here",
                bytes(following.leaves_free)
            ))
        } else {
            Step::Done
        };
        Ok(followed(&at_out, &at_err, step))
    }

    /// The SHA-256 of the two files on the server. Nothing where it has no program for that.
    pub async fn output_hashes(&self, job: &RecordId) -> Result<Option<[String; 2]>, Refusal> {
        let body = format!(
            "cd \"$jobs/{job}\" || exit 1\nif command -v sha256sum >/dev/null 2>&1; then sha256sum out err\n\
             elif command -v shasum >/dev/null 2>&1; then shasum -a 256 out err\nelse echo none; fi"
        );
        let said = self.at_jobs(&body).await?;
        let mut hashes = said.lines().filter_map(|line| {
            let hash = line.split_whitespace().next()?;
            let is_hash = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
            is_hash.then(|| hash.to_ascii_lowercase())
        });
        Ok(hashes.next().zip(hashes.next()).map(Into::into))
    }
}

fn followed(out: &AtomicU64, err: &AtomicU64, why: Step) -> Followed {
    Followed {
        out: out.load(Ordering::Relaxed),
        err: err.load(Ordering::Relaxed),
        why,
    }
}

fn lost(why: &Refusal, job: &RecordId) -> Refusal {
    Refusal::new(
        Cause::ConnectionLost,
        format!(
            "The connection broke while the output came: {}. The job goes on",
            why.message.trim_end_matches('.')
        ),
        format!("Look again: anyrig jobs output {job} --follow"),
    )
}

/// The SHA-256 of a file here, in small letters.
pub fn hash_of(path: &Path) -> Result<String, Refusal> {
    let read = || -> io::Result<String> {
        let mut file = File::open(path)?;
        let mut hash = Sha256::new();
        let mut piece = vec![0; 256 * 1024];
        loop {
            match file.read(&mut piece) {
                Ok(0) => break,
                Ok(count) => hash.update(&piece[..count]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    };
    read().map_err(|e| files::refusal(path, "read", &e))
}
