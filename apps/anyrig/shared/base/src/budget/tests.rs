use std::sync::Mutex;

use async_trait::async_trait;
use jiff::Timestamp;

use super::*;
use crate::child::{self, Child};

/// The time moves only when somebody sleeps.
struct Still(Mutex<Timestamp>);

impl Still {
    fn new() -> Self {
        Self(Mutex::new("2026-01-01T00:00:00Z".parse().expect("a time")))
    }

    fn move_by(&self, time: SignedDuration) {
        *self.0.lock().expect("a clock") += time;
    }
}

#[async_trait]
impl Clock for Still {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("a clock")
    }

    async fn sleep(&self, time: SignedDuration) {
        self.move_by(time);
    }
}

/// anyrig has 20 of it, and 60 come back in a minute.
const LISTS: Bucket = Bucket::each_second("lists", 40, 2);

fn budget() -> (tempfile::TempDir, Budget) {
    let dir = tempfile::tempdir().expect("a folder");
    let budget = Budget::of(dir.path(), "a", "work");
    (dir, budget)
}

/// How many calls go at once for this purpose.
async fn at_once(budget: &Budget, clock: &Still, purpose: Purpose) -> u32 {
    let mut taken = 0;
    while taken < 100 && budget.take(clock, "x", &LISTS, 1, purpose).await == Duration::ZERO {
        taken += 1;
    }
    taken
}

#[tokio::test]
async fn looks_leave_room_for_starts_and_both_leave_room_for_ends() {
    let (dir, budget) = budget();
    let clock = Still::new();
    assert_eq!(at_once(&budget, &clock, Purpose::Look).await, 10);
    assert_eq!(at_once(&budget, &clock, Purpose::Change).await, 5);
    assert_eq!(at_once(&budget, &clock, Purpose::End).await, 100);
    // Another region is another bucket.
    let free = budget.take(&clock, "y", &LISTS, 1, Purpose::Look).await;
    assert_eq!(free, Duration::ZERO);
    let all = used(dir.path(), &clock);
    assert_eq!((all.len(), all[0].last_minute), (2, 115));
    assert!(all[0].looks_wait_until.is_some() && all[1].looks_wait_until.is_none());
    clock.move_by(SignedDuration::from_mins(2));
    let all = used(dir.path(), &clock);
    assert_eq!((all[0].last_minute, all[0].looks_wait_until), (0, None));
}

#[tokio::test]
async fn a_wait_ends_and_takes_no_longer_than_a_minute() {
    let (_dir, budget) = budget();
    let clock = Still::new();
    at_once(&budget, &clock, Purpose::Look).await;
    let one = with(Purpose::Look, budget.spend(&clock, "x", &LISTS, 1)).await;
    assert_eq!(one, Duration::from_secs(1), "one comes back each second");
    for _ in 0..200 {
        budget.spend(&clock, "x", &LISTS, 1).await;
    }
    let after = with(Purpose::Look, budget.spend(&clock, "x", &LISTS, 1)).await;
    assert!(
        after > Duration::from_secs(20) && after <= LONGEST,
        "{after:?}"
    );
    // More than there ever is.
    let many = with(Purpose::Change, budget.spend(&clock, "x", &LISTS, 1000)).await;
    assert!(many <= LONGEST, "{many:?}");
}

#[tokio::test]
async fn a_word_of_the_provider_only_ever_lowers_the_count() {
    let (dir, budget) = budget();
    let clock = Still::new();
    budget.told_left(&clock, "x", &LISTS, 1000).await;
    assert_eq!(at_once(&budget, &clock, Purpose::Look).await, 10);
    budget.told_too_many(&clock, "x", &LISTS).await;
    assert_eq!(at_once(&budget, &clock, Purpose::Change).await, 0);
    let wait = budget.spend(&clock, "x", &LISTS, 1).await;
    assert_eq!(wait, Duration::ZERO, "nobody said why, so it may be an end");
    assert_eq!(used(dir.path(), &clock)[0].refused_at, Some(clock.now()));
}

#[tokio::test]
async fn a_wrong_clock_or_a_broken_file_stops_no_call() {
    let (dir, budget) = budget();
    let clock = Still::new();
    at_once(&budget, &clock, Purpose::Look).await;
    clock.move_by(SignedDuration::from_hours(-365 * 24));
    let wait = with(Purpose::Look, budget.spend(&clock, "x", &LISTS, 1)).await;
    assert!(wait <= Duration::from_secs(1), "{wait:?}");
    let file = dir.path().join("calls").join("a+work+x+lists.json");
    assert!(file.exists());
    files::write_private(&file, b"no JSON").expect("written");
    assert_eq!(at_once(&budget, &clock, Purpose::Look).await, 10);
    // Somebody holds it for ever.
    let _held = Lock::wait(&file.with_extension("lock")).expect("a lock");
    let began = std::time::Instant::now();
    let wait = budget.spend(&clock, "x", &LISTS, 1).await;
    assert_eq!(wait, Duration::ZERO, "an end goes on without it");
    assert!(began.elapsed() < Duration::from_secs(1));
    let wait = with(
        Purpose::Look,
        budget.take(&clock, "x", &LISTS, 1, Purpose::Look),
    )
    .await;
    assert!(!wait.is_zero(), "a look tries again");
}

#[test]
fn many_at_once_never_take_more_than_there_is() {
    let (dir, budget) = budget();
    let clock = Still::new();
    let taken = Mutex::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let work = at_once(&budget, &clock, Purpose::Change);
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let its = runtime.expect("a runtime").block_on(work);
                *taken.lock().expect("a count") += its;
            });
        }
    });
    assert_eq!(taken.into_inner().expect("a count"), 15);
    drop(dir);
}

const HOME: &str = "ANYRIG_TEST_HOME";

fn finished<T>(work: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    runtime.expect("a runtime").block_on(work)
}

/// The program that the test below kills.
#[test]
fn it_takes_a_call_in_a_program_of_its_own() {
    if !child::is_child() {
        return;
    }
    let home = std::env::var_os(HOME).expect("a home");
    let budget = Budget::of(Path::new(&home), "a", "work");
    finished(budget.take(&Still::new(), "x", &LISTS, 1, Purpose::Look));
}

/// It holds the file at that moment. The others go on as soon as it is dead, and what it had written counts.
#[test]
fn a_program_that_is_killed_while_it_takes_a_call_holds_nobody_up() {
    for (step, its) in [("budget.took", 0), ("budget.wrote", 1)] {
        let (dir, budget) = budget();
        let name = "budget::tests::it_takes_a_call_in_a_program_of_its_own";
        let vars = [(HOME, dir.path().as_os_str())];
        let mut one = Child::start(name, step, dir.path(), &vars);
        std::thread::scope(|scope| {
            let others: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        let clock = Still::new();
                        for _ in 0..2 {
                            let its = budget.spend(&clock, "x", &LISTS, 1);
                            finished(with(Purpose::Change, its));
                        }
                    })
                })
                .collect();
            one.kill();
            for other in others {
                other.join().expect("it went on");
            }
        });
        let all = used(dir.path(), &Still::new());
        assert_eq!((all.len(), all[0].last_minute), (1, 8 + its), "{step}");
    }
}
