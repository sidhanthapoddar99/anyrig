//! Slowing down together. A provider counts the calls of an account and not those of one program, so when it
//! says that there are too many, every anyrig of this home hears of it.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{files, home::Home, lock::Lock};

/// The first pause. Each word that comes after one is over doubles it.
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
/// After this long without such a word, the next one begins with the first pause again.
const FORGOTTEN: Duration = Duration::from_mins(5);

/// The pace that one login of one provider allows. It goes by the computer's own clock, because it is about
/// real calls.
#[derive(Clone, Debug)]
pub struct Pace {
    home: Home,
    name: String,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Told {
    /// Milliseconds since 1970.
    until: u64,
    pause: u64,
}

impl Pace {
    pub fn of(home: &Home, provider: &str, profile: &str) -> Self {
        Self {
            home: home.clone(),
            name: format!("pace-{}", word(&[provider, profile])),
        }
    }

    /// The provider said that there are too many calls. What cannot be written down slows only this program.
    pub fn told(&self) {
        let Ok(_lock) = Lock::wait(&self.home.lock(&self.name)) else {
            return;
        };
        let (now, first) = (now(), millis(FIRST));
        let pause = match self.read() {
            // Several programs hear the same word at the same time, and it counts once.
            Some(told) if now < told.until => return,
            Some(told) if now - told.until < millis(FORGOTTEN) => {
                (told.pause * 2).clamp(first, millis(LONGEST))
            }
            _ => first,
        };
        let told = Told {
            until: now + pause,
            pause,
        };
        if let Ok(bytes) = serde_json::to_vec(&told) {
            let _ = files::write_private(&self.file(), &bytes);
        }
    }

    /// How long nobody should look around there any more. An end never waits for this.
    pub fn rest(&self) -> Duration {
        let until = self.read().map_or(0, |told| told.until);
        Duration::from_millis(until.saturating_sub(now()))
    }

    fn file(&self) -> PathBuf {
        self.home.answer(&self.name)
    }

    fn read(&self) -> Option<Told> {
        let told = files::read_private(&self.file()).ok()??;
        let told: Told = serde_json::from_slice(&told).ok()?;
        // After the clock was set back it would stop every call for years.
        (told.until <= now() + millis(LONGEST)).then_some(told)
    }
}

/// A part of a file's name that stands for these words. Other words may give the same one.
pub fn word(words: &[&str]) -> String {
    let words = words.join("-");
    let letter = |letter: char| match letter {
        'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => letter,
        _ => '_',
    };
    words.chars().take(120).map(letter).collect()
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map(millis).unwrap_or_default()
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_to_one_program_slows_every_one_down_and_counts_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (one, two) = (Pace::of(&home, "a", "x"), Pace::of(&home, "a", "x"));
        let other = Pace::of(&home, "a", "y");
        assert_eq!(one.rest(), Duration::ZERO);
        one.told();
        assert!(two.rest() > Duration::ZERO && two.rest() <= FIRST);
        for _ in 0..10 {
            two.told();
        }
        assert!(one.rest() <= FIRST, "the same word came ten times");
        assert_eq!(other.rest(), Duration::ZERO, "another login goes on");

        // It is over, and the next word doubles it.
        let old = |until, pause| {
            let told = serde_json::to_vec(&Told { until, pause }).expect("JSON");
            files::write_private(&one.file(), &told).expect("written");
        };
        old(now() - 10, 8_000);
        one.told();
        let rest = one.rest();
        assert!(
            rest > Duration::from_secs(10) && rest <= Duration::from_secs(16),
            "{rest:?}"
        );
        old(now() - 10, 60_000);
        one.told();
        assert!(one.rest() <= LONGEST);
        old(now() - millis(FORGOTTEN) - 10, 60_000);
        one.told();
        assert!(one.rest() <= FIRST, "that was long ago");
        // The clock was set back a year.
        old(now() + 31_536_000_000, 1_000);
        assert_eq!(one.rest(), Duration::ZERO);
        files::write_private(&one.file(), b"no JSON").expect("written");
        assert_eq!(one.rest(), Duration::ZERO);
    }

    #[test]
    fn a_word_fits_into_the_name_of_a_file() {
        assert_eq!(word(&["aws", "my profile/../x"]), "aws-my_profile____x");
        assert_eq!(word(&["ä".repeat(500).as_str()]).len(), 120);
    }
}
