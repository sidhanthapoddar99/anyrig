//! One answer for everybody who asks the same at the same moment.
//!
//! Three open screens ask a provider for the same list. Whoever comes first asks, and the others wait for that
//! answer. It is good for a few seconds more. Only what people look at comes from here. Whatever decides about
//! money or about an end asks the provider itself, so an old price never starts a server and an old list never
//! ends one.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyrig_base::{files, home::Home, lock::Lock, pace::word};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::span,
};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// How long an answer is good for somebody who comes later.
const FRESH: Duration = Duration::from_secs(5);
/// While the provider asks to slow down, an answer that is not older than this is better than none.
const OLD: Duration = Duration::from_hours(24);

/// What is asked: the kind of the list, and where.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Question<'a> {
    pub(crate) list: &'a str,
    pub(crate) provider: &'a str,
    pub(crate) profile: &'a str,
    pub(crate) region: &'a str,
}

/// An answer, and what a person has to know of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heard<T> {
    pub(crate) answer: T,
    /// Why it is an old one.
    pub(crate) old: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Kept<T> {
    /// Another question can have the same name of a file.
    question: [String; 4],
    /// Milliseconds since 1970, by the computer's own clock.
    at: u64,
    answer: Result<T, Refusal>,
    /// The last answer that was none of the refusals, and when it came.
    good: Option<(u64, T)>,
}

/// Gives the answer that somebody else got a moment ago, or asks. A refusal is shared only with those who were
/// waiting for it already.
pub(crate) fn ask_once<T: Clone + Serialize + DeserializeOwned>(
    home: &Home,
    question: Question<'_>,
    ask: impl FnOnce() -> Result<T, Refusal>,
) -> Result<Heard<T>, Refusal> {
    let Question {
        list,
        provider,
        profile,
        region,
    } = question;
    let words = [list, provider, profile, region];
    let name = word(&words);
    let file = home.answer(&name);
    let began = now();
    let _lock = Lock::wait(&home.lock(&format!("ask-{name}")))?;
    let question = words.map(str::to_owned);
    let kept: Option<Kept<T>> = files::read_private(&file)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|kept: &Kept<T>| kept.question == question && kept.at <= now());
    let mut good = None;
    if let Some(kept) = kept {
        let is_ours = kept.at >= began;
        let is_fresh = kept.answer.is_ok() && began - kept.at.min(began) <= millis(FRESH);
        if is_ours || is_fresh {
            return known(kept.answer, kept.good.as_ref());
        }
        good = kept.good;
    }
    let answer = ask();
    let at = now();
    if let Ok(answer) = &answer {
        good = Some((at, answer.clone()));
    }
    let kept = Kept {
        question,
        at,
        answer,
        good,
    };
    if let Ok(bytes) = serde_json::to_vec(&kept) {
        // Without it the next one asks too, and nothing else is lost.
        let _ = files::write_private(&file, &bytes);
    }
    known(kept.answer, kept.good.as_ref())
}

/// The answer, or the last good one when the provider only asks to slow down.
fn known<T: Clone>(
    answer: Result<T, Refusal>,
    good: Option<&(u64, T)>,
) -> Result<Heard<T>, Refusal> {
    let why = match answer {
        Ok(answer) => return Ok(Heard { answer, old: None }),
        Err(why) => why,
    };
    let age = |at: u64| now().saturating_sub(at);
    match good {
        Some((at, answer)) if why.cause == Cause::RateLimited && age(*at) <= millis(OLD) => {
            let age = SignedDuration::from_millis(i64::try_from(age(*at)).unwrap_or(i64::MAX));
            Ok(Heard {
                answer: answer.clone(),
                old: Some(format!(
                    "This is from {} ago, because the provider asked anyrig to slow down",
                    span(age)
                )),
            })
        }
        _ => Err(why),
    }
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
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    use super::*;

    const QUESTION: Question<'_> = Question {
        list: "offers",
        provider: "fake",
        profile: "default",
        region: "nowhere-1",
    };

    fn home() -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        (dir, home)
    }

    fn slow_down() -> Refusal {
        Refusal::new(Cause::RateLimited, "too many", "wait")
    }

    /// Makes what is kept this much older.
    fn age(home: &Home, by: Duration) {
        let file = home.answer(&word(&["offers", "fake", "default", "nowhere-1"]));
        let bytes = files::read_private(&file).expect("read").expect("kept");
        let mut kept: Kept<u32> = serde_json::from_slice(&bytes).expect("JSON");
        kept.at -= millis(by);
        if let Some(good) = &mut kept.good {
            good.0 -= millis(by);
        }
        let bytes = serde_json::to_vec(&kept).expect("JSON");
        files::write_private(&file, &bytes).expect("written");
    }

    #[test]
    fn twenty_at_once_ask_once_and_all_hear_the_answer() {
        let (_dir, home) = home();
        let calls = AtomicUsize::new(0);
        let barrier = std::sync::Barrier::new(20);
        thread::scope(|scope| {
            for _ in 0..20 {
                scope.spawn(|| {
                    barrier.wait();
                    let answer = ask_once(&home, QUESTION, || {
                        calls.fetch_add(1, Ordering::Relaxed);
                        thread::sleep(Duration::from_millis(50));
                        Ok(7)
                    });
                    assert_eq!(answer.expect("an answer").answer, 7);
                });
            }
        });
        assert_eq!(calls.into_inner(), 1);
    }

    #[test]
    fn a_later_question_gets_an_answer_of_its_own() {
        let (_dir, home) = home();
        assert_eq!(
            ask_once(&home, QUESTION, || Ok(1)).expect("asked").answer,
            1
        );
        age(&home, FRESH + Duration::from_secs(1));
        assert_eq!(
            ask_once(&home, QUESTION, || Ok(2)).expect("asked").answer,
            2
        );
        // Another region is another question, and so is one whose name of a file is the same.
        for (region, its) in [("nowhere-2", 3), ("nowhere 1", 4), ("nowhere/1", 5)] {
            let other = Question { region, ..QUESTION };
            let heard = ask_once(&home, other, || Ok(its)).expect("asked");
            assert_eq!(heard.answer, its, "{region}");
        }
    }

    #[test]
    fn a_refusal_is_for_those_who_waited_and_nobody_else() {
        let (_dir, home) = home();
        let offline = || Err(Refusal::new(Cause::Unreachable, "no network", "look"));
        assert!(ask_once::<u32>(&home, QUESTION, offline).is_err());
        thread::sleep(Duration::from_millis(5));
        assert_eq!(
            ask_once(&home, QUESTION, || Ok(4)).expect("asked").answer,
            4
        );
    }

    #[test]
    fn an_old_answer_is_given_only_when_the_provider_asks_to_slow_down_and_it_says_so() {
        let (_dir, home) = home();
        ask_once(&home, QUESTION, || Ok(5)).expect("asked");
        age(&home, Duration::from_mins(3));
        let old = ask_once::<u32>(&home, QUESTION, || Err(slow_down())).expect("the old one");
        assert_eq!(old.answer, 5);
        assert_eq!(
            old.old.as_deref(),
            Some("This is from 3m 00s ago, because the provider asked anyrig to slow down")
        );
        age(&home, Duration::from_secs(1));
        let offline = || Err(Refusal::new(Cause::Unreachable, "no network", "look"));
        assert!(ask_once::<u32>(&home, QUESTION, offline).is_err());
        age(&home, OLD);
        let too_old = ask_once::<u32>(&home, QUESTION, || Err(slow_down()));
        assert_eq!(too_old.expect_err("a day old").cause, Cause::RateLimited);
    }
}
