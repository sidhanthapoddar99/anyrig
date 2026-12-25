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
fn whoever_needs_a_new_answer_gets_one_and_leaves_it_for_the_others() {
    let (_dir, home) = home();
    ask_once(&home, QUESTION, || Ok(1)).expect("asked");
    age(&home, Duration::from_secs(1));
    let new = ask_within(&home, QUESTION, Duration::ZERO, FRESH, |_| Ok(2)).expect("asked");
    assert_eq!(new.answer, 2);
    assert_eq!(
        ask_once(&home, QUESTION, || Ok(3)).expect("asked").answer,
        2
    );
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

/// A program that was stopped in the middle of its question holds the lock and never answers.
#[test]
fn nobody_waits_longer_than_they_said_for_the_question_of_another() {
    let (_dir, home) = home();
    let name = word(&["offers", "fake", "default", "nowhere-1"]);
    let held = Lock::wait(&home.lock(&format!("ask-{name}"))).expect("a lock");
    let limit = Duration::from_millis(200);
    let began = Instant::now();
    let refused = ask_within::<u32>(&home, QUESTION, FRESH, limit, |_| {
        panic!("nobody may ask beside it")
    });
    assert_eq!(refused.expect_err("no answer").cause, Cause::Busy);
    assert!(began.elapsed() < Duration::from_secs(5));
    drop(held);
    let left = ask_within(&home, QUESTION, FRESH, limit, Ok);
    assert!(left.expect("asked").answer <= limit);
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
