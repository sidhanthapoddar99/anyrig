//! How many calls anyrig makes at a provider, planned before they are made.
//!
//! A provider allows an account so many calls, and it counts them in buckets: a bucket holds a number of calls,
//! and a number comes back each minute. Every program of this home takes from the same buckets here, so that
//! together they stay below what the provider allows.
//!
//! - anyrig plans with half of each published limit, because the provider's own console, other tools and a second
//!   login on the same account draw from the same bucket.
//! - Whoever only looks stops at half of that, and a start at a quarter. The rest is kept for ends, which never
//!   wait here at all.
//!
//! It is good manners and no proof. When a provider refuses a call all the same, whoever made it says so here and
//! the bucket is empty. Nothing about an end depends on a file in here: one that cannot be read or locked stops
//! nobody.

mod purpose;
mod state;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use jiff::SignedDuration;

pub use purpose::{Purpose, purpose, with};
pub use state::{Bucket, Used};

use crate::{clock::Clock, files, home::Home, lock::Lock, steps};
use state::State;

/// The longest that a call waits here. After that it is made, because a plan that is wrong must not stop anyrig.
pub const LONGEST: Duration = Duration::from_secs(60);
/// How long a file of the budget may be held by others before a call stops waiting for it.
const HELD: Duration = Duration::from_secs(1);
/// The same for a call that an end needs. It is only counted, so it is not worth a wait.
const HELD_FOR_AN_END: Duration = Duration::from_millis(100);
/// The pause before a call that others were in front of all that time tries again.
const AGAIN: Duration = Duration::from_millis(250);

/// What one login of one provider has left in one region.
#[derive(Clone, Debug)]
pub struct Budget {
    folder: PathBuf,
    provider: String,
    profile: String,
}

impl Budget {
    /// The one that all programs of this home share. It writes nothing before the first call.
    pub fn of(home: &Path, provider: &str, profile: &str) -> Self {
        Self {
            folder: Home::calls_in(home),
            provider: provider.to_owned(),
            profile: profile.to_owned(),
        }
    }

    /// Takes `count` calls out of the bucket, and waits before that as long as this purpose has to. It gives back
    /// how long that was by this clock. Nothing in here ever refuses a call.
    pub async fn spend(
        &self,
        clock: &dyn Clock,
        region: &str,
        bucket: &Bucket,
        count: u32,
    ) -> Duration {
        let purpose = purpose();
        let (mut waited, began) = (Duration::ZERO, Instant::now());
        loop {
            let wait = self.take(clock, region, bucket, count, purpose).await;
            if wait.is_zero() {
                return waited;
            }
            // To stand before a file that others hold takes real time, whatever clock the caller has.
            let wait = wait.min(LONGEST.saturating_sub(waited.max(began.elapsed())));
            if wait.is_zero() {
                // It goes all the same, so it counts all the same.
                self.take(clock, region, bucket, count, Purpose::End).await;
                return waited;
            }
            clock
                .sleep(SignedDuration::try_from(wait).unwrap_or(SignedDuration::from_secs(1)))
                .await;
            waited += wait;
        }
    }

    /// Takes them now and gives back zero, or takes nothing and says how long it is until they may be there. A
    /// look that had taken its calls before it waits would stand in front of every start that comes meanwhile.
    pub async fn take(
        &self,
        clock: &dyn Clock,
        region: &str,
        bucket: &Bucket,
        count: u32,
        purpose: Purpose,
    ) -> Duration {
        let held = if purpose == Purpose::End {
            HELD_FOR_AN_END
        } else {
            HELD
        };
        let taken = self.change(clock, region, bucket, held, |state, now| {
            state.take(now, count, purpose)
        });
        match taken.await {
            Ok(wait) => wait,
            Err(Missed::Busy) if purpose != Purpose::End => AGAIN,
            Err(_) => Duration::ZERO,
        }
    }

    /// The provider said how many calls are left. It only ever lowers what is counted here, because the answer may
    /// be older than the calls of others.
    pub async fn told_left(&self, clock: &dyn Clock, region: &str, bucket: &Bucket, left: u32) {
        let told = self.change(clock, region, bucket, HELD_FOR_AN_END, |state, now| {
            state.told_left(now, left);
        });
        let _ = told.await;
    }

    /// The provider refused a call because there were too many, so this bucket is empty whatever was counted.
    pub async fn told_too_many(&self, clock: &dyn Clock, region: &str, bucket: &Bucket) {
        let told = self.change(clock, region, bucket, HELD_FOR_AN_END, |state, now| {
            state.told_too_many(now);
        });
        let _ = told.await;
    }

    /// Changes the state of one bucket as one step for every program.
    async fn change<T>(
        &self,
        clock: &dyn Clock,
        region: &str,
        bucket: &Bucket,
        held: Duration,
        act: impl FnOnce(&mut State, i64) -> T,
    ) -> Result<T, Missed> {
        files::private_folder(&self.folder).map_err(|_| Missed::Broken)?;
        let whose = [&self.provider, &self.profile, region, bucket.name].map(str::to_owned);
        let file = self.folder.join(file_name(&whose));
        let lock = Lock::wait_for(&file.with_extension("lock"), held).await;
        let _lock = lock.map_err(|_| Missed::Broken)?.ok_or(Missed::Busy)?;
        let now = clock.now().as_millisecond();
        let mut state = State::read(&file)
            .filter(|state| state.is(&whose, bucket))
            .unwrap_or_else(|| State::full(whose, bucket, now));
        let result = act(&mut state, now);
        steps::reached("budget.took");
        state.write(&file);
        steps::reached("budget.wrote");
        Ok(result)
    }
}

/// Why nothing could be counted.
enum Missed {
    /// Others held the file all the time.
    Busy,
    /// The folder or the file cannot be used, and waiting does not change that.
    Broken,
}

/// How every bucket of this home stands that somebody took from. It asks no provider and waits for nobody.
pub fn used(home: &Path, clock: &dyn Clock) -> Vec<Used> {
    let now = clock.now().as_millisecond();
    let files = std::fs::read_dir(Home::calls_in(home));
    let files = files.into_iter().flatten().flatten().map(|one| one.path());
    let states = files.filter(|path| path.extension().is_some_and(|end| end == "json"));
    let mut all: Vec<_> = states
        .filter_map(|path| State::read(&path))
        .map(|state| state.used(now))
        .collect();
    all.sort_by(|a, b| {
        let key = |its: &Used| {
            let place = (its.provider.clone(), its.profile.clone());
            (place, its.region.clone(), its.bucket.clone())
        };
        key(a).cmp(&key(b))
    });
    all
}

/// Every byte that no name of a file may have stands there as its number, so no two buckets share a file.
fn file_name(whose: &[String; 4]) -> String {
    let word = |word: &String| {
        word.bytes().fold(String::new(), |mut all, byte| {
            if byte.is_ascii_alphanumeric() || b"-_".contains(&byte) {
                all.push(char::from(byte));
            } else {
                all.push_str(&format!("%{byte:02x}"));
            }
            all
        })
    };
    let words: Vec<_> = whose.iter().map(word).collect();
    let name = words.join("+");
    // A longer one could not be made. What stands in the file says whose it is, and only the count is lost then.
    format!("{}.json", &name[..name.len().min(200)])
}

#[cfg(test)]
mod tests;
