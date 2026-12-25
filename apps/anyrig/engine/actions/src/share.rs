//! One answer for everybody who asks the same at the same moment.
//!
//! Three open screens ask a provider for the same list. Whoever comes first asks, and the others wait for that
//! answer. It is good for a few seconds more. Only what people look at comes from here. Whatever decides about
//! money or about an end asks the provider itself, so an old price never starts a server and an old list never
//! ends one.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyrig_base::{files, home::Home, lock::Lock, pace::word};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::span,
};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{beforehand::apart, quota, reserved};

/// So long an answer is as good as a new one, because several screens open at the same moment.
pub(crate) const MOMENT: Duration = Duration::from_secs(5);
/// How long an answer is good for somebody who comes later.
const FRESH: Duration = MOMENT;
/// The same for what changes only when a server starts or ends, or when a person asks the provider for more.
const FRESH_ACCOUNT: Duration = Duration::from_secs(60);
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

/// How long an answer to this kind of question is good for somebody who comes later.
pub(crate) fn fresh(list: &str) -> Duration {
    match list {
        quota::LIST | reserved::LIST => FRESH_ACCOUNT,
        _ => FRESH,
    }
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
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "the two lists that are here say themselves how old an answer may be"
    )
)]
pub(crate) fn ask_once<T: Clone + Serialize + DeserializeOwned>(
    home: &Home,
    question: Question<'_>,
    ask: impl FnOnce() -> Result<T, Refusal>,
) -> Result<Heard<T>, Refusal> {
    let ask = |_| ask();
    ask_within(home, question, fresh(question.list), quota::LIMIT, ask)
}

/// The same, with an answer that is no older than `fresh`. With no time at all it is one that nobody had before this
/// question, so only those who wait at the same moment share it. All of it takes no longer than `limit`, and `ask`
/// hears how much of that is left, because the one who asks already may have been stopped and never give an answer.
pub(crate) fn ask_within<T: Clone + Serialize + DeserializeOwned>(
    home: &Home,
    question: Question<'_>,
    fresh: Duration,
    limit: Duration,
    ask: impl FnOnce(Duration) -> Result<T, Refusal>,
) -> Result<Heard<T>, Refusal> {
    let start = Instant::now();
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
    let path = home.lock(&format!("ask-{name}"));
    let lock = apart(Lock::wait_for(&path, limit))?;
    let _lock = lock.ok_or_else(|| no_answer_yet(limit))?;
    let question = words.map(str::to_owned);
    let kept: Option<Kept<T>> = files::read_private(&file)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|kept: &Kept<T>| kept.question == question && kept.at <= now());
    let mut good = None;
    if let Some(kept) = kept {
        let is_ours = kept.at >= began;
        let is_fresh = kept.answer.is_ok() && began - kept.at.min(began) < millis(fresh);
        if is_ours || is_fresh {
            return known(kept.answer, kept.good.as_ref());
        }
        good = kept.good;
    }
    let answer = ask(limit.saturating_sub(start.elapsed()));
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

fn no_answer_yet(limit: Duration) -> Refusal {
    Refusal::new(
        Cause::Busy,
        format!(
            "Another anyrig asked the provider the same, and no answer came within {} seconds",
            limit.as_secs().max(1)
        ),
        "Ask again. If it stays, look for an anyrig that was stopped halfway",
    )
}

/// The last good answer to a question, when somebody got one no longer ago than `not_older`. It asks nobody.
pub(crate) fn heard_before<T: DeserializeOwned>(
    home: &Home,
    question: Question<'_>,
    not_older: Duration,
) -> Option<T> {
    let words = [
        question.list,
        question.provider,
        question.profile,
        question.region,
    ];
    let bytes = files::read_private(&home.answer(&word(&words))).ok()??;
    let kept: Kept<T> = serde_json::from_slice(&bytes).ok()?;
    let (at, answer) = kept.good.filter(|_| kept.question == words)?;
    (at <= now() && now() - at <= millis(not_older)).then_some(answer)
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
mod tests;
