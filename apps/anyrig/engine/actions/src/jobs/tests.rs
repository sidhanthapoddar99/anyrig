//! What a screen can bring about, on the fake provider.

use std::{
    thread,
    time::{Duration, Instant},
};

use anyrig_base::{files, home::Home};
use anyrig_config::Place;
use anyrig_fake::{Doors, Fake, NAME, Operation, TYPE, Trouble};
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::Cause,
    id::{NodeId, RecordId},
    money::Usd,
    record::Record,
};
use jiff::SignedDuration;

use super::{Job, Jobs, Search, State, StepState};
use crate::{
    Providers,
    form::{Field, Form},
};

mod first;
mod looks;
mod projects;

const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |name| name,
    is_built: |_| true,
    is_tried: |_| false,
    open: |_, profile, home| Ok(Box::new(Fake::at(home.root()).with_login(profile))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
    answer: std::time::Duration::from_secs(5),
    wake: |_| {},
};

/// $0.36 an hour for two hours.
const TWO_HOURS: Usd = Usd::from_micros(720_000);

struct Rig {
    // Before the folder, because the doors live in it.
    _doors: Doors,
    fake: Fake,
    home: Home,
    jobs: Jobs,
    _folder: tempfile::TempDir,
}

impl Rig {
    fn new(caps: &str) -> Self {
        Self::with(caps, PROVIDERS)
    }

    fn with(caps: &str, providers: Providers) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let home = Home::at(&folder.path().join("home")).expect("a home");
        let account =
            "[accounts.work]\nprovider = \"fake\"\nprofile = \"p\"\nregion = \"nowhere-1\"\n";
        let config = format!("defaults.account = \"work\"\n{caps}\n{account}");
        files::write_private(&home.config(), config.as_bytes()).expect("written");
        let fake = Fake::at(home.root());
        Self {
            _doors: fake.answer_ssh(4),
            jobs: Jobs::new(providers, home.clone(), Some(place(&home)), || {}),
            fake,
            home,
            _folder: folder,
        }
    }

    /// The time in which an answer is shared is over.
    fn a_while_later(&self) {
        let folder = self.home.answer("any").with_file_name("");
        for file in std::fs::read_dir(folder).expect("read") {
            std::fs::remove_file(file.expect("read").path()).expect("deleted");
        }
    }

    fn job(&self, key: &str) -> Job {
        let mut jobs = self.jobs.list().into_iter();
        jobs.find(|job| job.key == key).expect("a job")
    }

    /// Waits until the job is finished.
    fn result(&self, key: &str) -> Job {
        self.when(key, |job| !job.state.is_at_work())
    }

    fn when(&self, key: &str, is_so: impl Fn(&Job) -> bool) -> Job {
        let began = Instant::now();
        loop {
            let job = self.job(key);
            if is_so(&job) {
                return job;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "{job:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// A server that runs, by its name.
    fn started(&self, name: &str) -> RecordId {
        let key = format!("start-{}", self.jobs.list().len());
        let job = self.jobs.start(&key, &named(name), TWO_HOURS, None);
        job.expect("it begins");
        let done = self.result(&key);
        assert_eq!(done.state, State::Done, "{done:?}");
        done.servers[0].clone()
    }

    fn record(&self, id: &RecordId) -> Record {
        match Store::open(&self.home).expect("a store").get(id) {
            Ok(Some(Row::Sound(record))) => *record,
            other => panic!("no record: {other:?}"),
        }
    }
}

/// Beside the home, as the folder of a project is.
fn place(home: &Home) -> Place {
    let folder = home.root().with_file_name("project");
    std::fs::create_dir_all(&folder).expect("made");
    Place::at(folder, None)
}

fn named(name: &str) -> Form {
    Form {
        server_type: TYPE.to_owned(),
        time: "2h".to_owned(),
        name: name.to_owned(),
        ..Form::default()
    }
}

const DAY: &str = "caps.day = 10";

#[test]
fn a_start_is_quoted_first_and_a_repeat_gives_the_same_one_back() {
    let rig = Rig::new(DAY);
    let form = named("demo");
    let quote = rig.jobs.quote_start(&form).expect("a quote");
    assert_eq!(quote.most, TWO_HOURS);
    let facts: Vec<_> = quote.facts.iter().map(|fact| fact.name).collect();
    assert_eq!(
        facts,
        [
            "Price",
            "Ends by itself",
            "Most it can cost",
            "Left after it"
        ]
    );
    assert_eq!(rig.fake.starts(), 0);

    let first = rig
        .jobs
        .start("k", &form, quote.most, None)
        .expect("it begins");
    let again = rig
        .jobs
        .start("k", &form, quote.most, None)
        .expect("the same");
    assert_eq!((first.key, first.began_at), (again.key, again.began_at));
    let done = rig.result("k");
    assert_eq!(done.state, State::Done, "{done:?}");
    assert_eq!(done.title, "demo was started");
    assert!(
        done.says
            .is_some_and(|says| says.contains("ends by itself"))
    );
    assert!(done.steps.iter().all(|step| step.state == StepState::Done));
    let after = rig
        .jobs
        .start("k", &form, quote.most, None)
        .expect("the same");
    assert_eq!(after.servers, done.servers);
    let other = rig.jobs.start("k", &named("other"), quote.most, None);
    assert_eq!(other.expect_err("taken").refusal.cause, Cause::KeyTaken);
    assert_eq!(rig.fake.starts(), 1);

    // Another anyrig on this computer finds the server by the key too.
    let service = Jobs::new(PROVIDERS, rig.home.clone(), None, || {});
    service
        .start("k", &form, quote.most, None)
        .expect("it begins");
    let began = Instant::now();
    while service.is_at_work() && began.elapsed() < Duration::from_secs(30) {
        thread::sleep(Duration::from_millis(5));
    }
    let reused = service.list().remove(0);
    assert_eq!(reused.title, "demo still runs", "{reused:?}");
    assert_eq!(rig.fake.starts(), 1);
}

#[test]
fn a_price_that_rose_since_it_was_seen_starts_and_extends_nothing() {
    let rig = Rig::new(DAY);
    let id = rig.started("runs");
    let longer = rig.jobs.quote_extension(&id, "1h").expect("a quote");
    let quote = rig.jobs.quote_start(&named("demo")).expect("a quote");
    rig.fake.raise_price();
    rig.jobs
        .start("k", &named("demo"), quote.most, None)
        .expect("it begins");
    let failed = rig.result("k");
    let failure = failed.failure.expect("a failure");
    assert_eq!(failed.state, State::Failed);
    assert_eq!(failure.refusal.cause, Cause::CapReached);
    assert!(failure.refusal.message.contains("rose since you saw it"));
    assert_eq!(failure.left.may_run, []);
    assert_eq!(failure.left.says, "Nothing was started.");
    assert_eq!(rig.fake.starts(), 1);

    let less = Usd::from_micros(longer.most.micros() - 1);
    let job = rig.jobs.extend("e", &id, longer.end, less);
    job.expect("it begins");
    let failure = rig.result("e").failure.expect("a failure");
    assert_eq!(failure.refusal.cause, Cause::CapReached);
    assert!(failure.left.says.contains("runs on and costs money until"));
}

#[test]
fn a_start_that_is_told_to_stop_ends_its_server() {
    let rig = Rig::new(DAY);
    rig.fake.make_trouble(Operation::Start, Trouble::Silent);
    rig.jobs
        .start("k", &named("demo"), TWO_HOURS, None)
        .expect("it begins");
    let waits = rig.when("k", |job| job.steps[1].state == StepState::Now);
    assert_eq!(waits.servers.len(), 1);
    assert_eq!(
        rig.jobs.forget("k").expect_err("at work").cause,
        Cause::Busy
    );
    assert_eq!(rig.jobs.stop("k").expect("told").state, State::Stopping);
    rig.jobs.stop("k").expect("told already");
    let stopped = rig.result("k");
    assert_eq!(stopped.state, State::Stopped, "{stopped:?}");
    assert_eq!(stopped.title, "Starting demo was stopped");
    let left = stopped.failure.expect("why").left;
    assert_eq!(left.may_run, []);
    assert_eq!(
        left.says,
        "The provider says that the server is gone again."
    );
    assert_eq!(rig.fake.left(), []);
    rig.jobs.forget("k").expect("off the screen");
    assert_eq!(rig.jobs.list(), []);
}

#[test]
fn a_failure_says_whether_something_may_still_cost_money() {
    let rig = Rig::new(DAY);
    // It has no timer, so it is ended again, and that does not work either.
    rig.fake.make_trouble(Operation::Start, Trouble::NoTimer);
    rig.fake.make_trouble(Operation::End, Trouble::Offline);
    rig.jobs
        .start("k", &named("demo"), TWO_HOURS, None)
        .expect("it begins");
    let failed = rig.result("k");
    let left = failed.failure.expect("a failure").left;
    assert_eq!(left.may_run, failed.servers);
    assert!(left.says.contains("may still run and cost money"));
    assert_eq!(rig.fake.left().len(), 1);

    rig.fake.make_trouble(Operation::Start, Trouble::NoCapacity);
    rig.jobs
        .start("n", &named("demo"), TWO_HOURS, None)
        .expect("it begins");
    let failed = rig.result("n");
    // The next start has settled what the one before had left.
    assert_eq!(failed.notes.len(), 1, "{failed:?}");
    let failure = failed.failure.expect("a failure");
    assert_eq!(failure.field, Some(Field::ServerType));
    assert_eq!(failure.left.says, "Nothing was started.");
    assert_eq!(rig.fake.left(), []);
}

#[test]
fn a_later_end_is_moved_once_however_often_it_is_asked_for() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    let old = rig.record(&id).server().and_then(|it| it.proved_end);
    let quote = rig.jobs.quote_extension(&id, "1h").expect("a quote");
    assert_eq!(Some(quote.plan.old_end), old);
    for key in ["a", "a", "b"] {
        let job = rig.jobs.extend(key, &id, quote.end, quote.most);
        job.expect("it begins");
        rig.result(key);
    }
    assert_eq!(rig.job("a").state, State::Done);
    // Another form that saw the same end finds that the server runs that long already.
    assert_eq!(rig.job("b").state, State::Failed);
    let new = rig.record(&id).server().and_then(|it| it.proved_end);
    assert_eq!(new, old.map(|old| old + SignedDuration::from_hours(1)));
}

#[test]
fn an_end_needs_the_whole_name_and_the_id_when_two_share_it() {
    let rig = Rig::new(DAY);
    let first = rig.started("demo");
    let ids = std::slice::from_ref(&first);
    let quote = rig.jobs.quote_end(ids).expect("a quote");
    assert_eq!(quote.word, "demo");
    for wrong in ["", "dem", "Demo", "demo2", "1"] {
        let refusal = rig.jobs.end("e", ids, wrong).expect_err(wrong);
        assert_eq!(refusal.cause, Cause::Usage, "{wrong}");
    }
    let second = rig.started("demo");
    let quote = rig.jobs.quote_end(ids).expect("a quote");
    assert_eq!(quote.word, first.as_str());
    assert!(quote.asks.contains("2 open servers are called demo"));
    rig.jobs.end("e", ids, "demo").expect_err("two have it");
    rig.jobs
        .end("e", ids, second.as_str())
        .expect_err("the other one");
    assert_eq!(rig.fake.left().len(), 2);

    rig.jobs.end("e", ids, first.as_str()).expect("it begins");
    let done = rig.result("e");
    assert_eq!(done.title, "demo is gone", "{done:?}");
    assert_eq!(rig.fake.left().len(), 1);
    // The name alone is enough again.
    let ids = std::slice::from_ref(&second);
    rig.jobs.end("f", ids, " demo ").expect("it begins");
    assert_eq!(rig.result("f").state, State::Done);
    assert_eq!(rig.fake.left(), []);
    let gone = rig.jobs.quote_end(ids).expect_err("gone");
    assert_eq!(gone.cause, Cause::NotFound);
}

#[test]
fn several_end_by_their_number_and_one_that_fails_is_named() {
    let rig = Rig::new(DAY);
    let ids = [rig.started("a"), rig.started("b"), rig.started("c")];
    let quote = rig.jobs.quote_end(&ids[..2]).expect("a quote");
    assert_eq!((quote.servers.len(), quote.word.as_str()), (2, "2"));
    for wrong in ["", "a", "3", "yes"] {
        rig.jobs.end("e", &ids[..2], wrong).expect_err(wrong);
    }
    assert_eq!(rig.fake.left().len(), 3);
    rig.fake.make_trouble(Operation::End, Trouble::Offline);
    rig.jobs.end("e", &ids[..2], "2").expect("it begins");
    let failed = rig.result("e");
    assert_eq!(failed.title, "Ending 2 servers failed", "{failed:?}");
    let left = failed.failure.expect("a failure").left;
    assert_eq!(left.may_run.len(), 1);
    let open = rig.fake.left();
    assert_eq!(open.len(), 2);
    let its_tag = |id: &RecordId| open.iter().any(|one| one.tag.as_ref() == Some(id));
    assert!(its_tag(&left.may_run[0]) && its_tag(&ids[2]));
    let states: Vec<_> = failed.steps.iter().map(|step| step.state).collect();
    assert!(states.contains(&StepState::Done) && states.contains(&StepState::NotDone));
}

#[test]
fn what_another_computer_asked_for_is_not_ended_here() {
    let rig = Rig::new(DAY);
    let id = rig.started("theirs");
    let mut record = rig.record(&id);
    record.requester = NodeId::from_key_hash(&[9; 32]);
    let store = Store::open(&rig.home).expect("a store");
    store.write(|write| write.put(&record)).expect("written");
    let ids = std::slice::from_ref(&id);
    assert_eq!(
        rig.jobs.quote_end(ids).expect_err("no").cause,
        Cause::NotOurs
    );
    let ended = rig.jobs.end("e", ids, "theirs");
    assert_eq!(ended.expect_err("no").cause, Cause::NotOurs);
    assert_eq!(rig.fake.left().len(), 1);
}

#[test]
fn a_refusal_stands_beside_the_field_that_caused_it() {
    let rig = Rig::new("caps.day = 1\ncaps.hours = 12");
    let field = |change: fn(&mut Form)| {
        let mut form = named("demo");
        change(&mut form);
        let wrong = rig.jobs.quote_start(&form).expect_err("a refusal");
        (wrong.field, wrong.refusal.cause)
    };
    type Change = fn(&mut Form);
    let cases: [(Change, Option<Field>, Cause); 6] = [
        (
            |form| form.server_type = "t3.smal".to_owned(),
            Some(Field::ServerType),
            Cause::WrongRegion,
        ),
        (
            |form| form.account = "nobody".to_owned(),
            Some(Field::Account),
            Cause::Usage,
        ),
        (
            |form| form.time = "30m".to_owned(),
            Some(Field::Time),
            Cause::Usage,
        ),
        // Over the cap of the day.
        (
            |form| form.time = "3h".to_owned(),
            Some(Field::Time),
            Cause::CapReached,
        ),
        // Over what this person allows for this one.
        (
            |form| form.max_usd = "0.5".to_owned(),
            Some(Field::MaxUsd),
            Cause::CapReached,
        ),
        // Both, and only the time or the cap helps.
        (
            |form| {
                form.max_usd = "2".to_owned();
                form.time = "4h".to_owned();
            },
            Some(Field::Time),
            Cause::CapReached,
        ),
    ];
    for (change, wanted, cause) in cases {
        assert_eq!(field(change), (wanted, cause));
    }
    let rig = Rig::new("");
    let wrong = rig.jobs.quote_start(&named("demo")).expect_err("no cap");
    assert_eq!((wrong.field, wrong.refusal.cause), (None, Cause::NoCap));
}

#[test]
fn a_program_that_ends_stops_its_starts_and_begins_nothing_new() {
    let rig = Rig::new(DAY);
    let id = rig.started("runs");
    rig.fake.make_trouble(Operation::Start, Trouble::Silent);
    rig.jobs
        .start("k", &named("demo"), TWO_HOURS, None)
        .expect("it begins");
    rig.when("k", |job| job.steps[1].state == StepState::Now);
    let cut_off = rig.jobs.cut_off().expect("it is at work").message;
    assert!(
        cut_off.contains("may still run and cost money"),
        "{cut_off}"
    );
    let left = rig.jobs.close();
    assert_eq!(left.len(), 1);
    let late = rig.jobs.start("late", &named("late"), TWO_HOURS, None);
    assert_eq!(late.expect_err("too late").refusal.cause, Cause::Busy);
    let ids = std::slice::from_ref(&id);
    assert_eq!(
        rig.jobs.end("e", ids, "runs").expect_err("too late").cause,
        Cause::Busy
    );
    assert_eq!(rig.result("k").state, State::Stopped);
    assert!(rig.jobs.cut_off().is_none());
    assert_eq!(
        rig.fake.left().len(),
        1,
        "the one that ran before still runs"
    );
}

#[test]
fn the_types_of_an_account_come_with_their_prices() {
    let rig = Rig::new(DAY);
    let offers = rig.jobs.offers(&Search::default()).expect("a list");
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].server_type, TYPE);
    assert_eq!(offers[0].price, "$0.36/h");
    let elsewhere = Search {
        region: "elsewhere".to_owned(),
        ..Search::default()
    };
    assert_eq!(rig.jobs.offers(&elsewhere).expect("a list"), []);

    // What a provider said a moment ago is good for the next one who looks, and it is asked once.
    rig.fake.count();
    rig.fake.rent_more_types();
    let same = rig.jobs.offers(&Search::default()).expect("a list");
    assert_eq!((same.len(), rig.fake.calls(Operation::Offers)), (1, 0));
    rig.a_while_later();
    let all = rig.jobs.offers(&Search::default()).expect("a list").len();
    let need = |need: &str| Search {
        need: need.to_owned(),
        ..Search::default()
    };
    let fit = rig.jobs.offers(&need("cpus=1")).expect("a list");
    assert!((1..all).contains(&fit.len()), "{} of {all}", fit.len());
    assert!(fit.iter().all(|one| one.specs.cpus.is_some()));
    let wrong = rig.jobs.offers(&need("cores=1")).expect_err("no need");
    assert_eq!(wrong.refusal.cause, Cause::Usage);
}
