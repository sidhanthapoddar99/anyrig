//! The time of a test in which several programs take part: the test, the stand-in, the program `anyrig` and whatever
//! runs in the sessions. It is the computer's own, moved on by what stands in one file that all of them read.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use anyrig_base::clock::Clock;
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

/// Each line is a number of milliseconds by which the time was moved on. Lines are only added, so two programs that
/// move it at once lose nothing.
const FILE: &str = "google-colab-clock";
/// A pause lasts this long at most, and the time moves on by the rest of it.
const PAUSE: Duration = Duration::from_millis(20);

#[derive(Clone, Debug)]
pub struct SharedClock(PathBuf);

impl SharedClock {
    /// The one of the stand-in in this folder.
    pub fn at(folder: &Path) -> Self {
        Self(folder.join(FILE))
    }

    pub(crate) fn file(&self) -> &Path {
        &self.0
    }

    pub fn pass(&self, time: SignedDuration) {
        let file = OpenOptions::new().create(true).append(true).open(&self.0);
        let line = format!("{}\n", time.as_millis());
        file.and_then(|mut file| file.write_all(line.as_bytes()))
            .expect("the time moves on");
    }

    fn moved(&self) -> SignedDuration {
        let text = fs::read_to_string(&self.0).unwrap_or_default();
        let all = text.lines().filter_map(|line| line.parse::<i64>().ok());
        SignedDuration::from_millis(all.sum())
    }
}

#[async_trait]
impl Clock for SharedClock {
    fn now(&self) -> Timestamp {
        Timestamp::now() + self.moved()
    }

    async fn sleep(&self, time: SignedDuration) {
        let pause = time.unsigned_abs().min(PAUSE);
        tokio::time::sleep(pause).await;
        let rest = time - SignedDuration::try_from(pause).unwrap_or(SignedDuration::ZERO);
        if rest > SignedDuration::ZERO {
            self.pass(rest);
        }
    }
}
