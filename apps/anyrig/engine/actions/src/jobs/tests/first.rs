//! Looking first: the records are compared with the provider before anything changes, and a provider without an
//! answer stops what costs money and never an end.

use anyrig_types::server::ServerState;

use super::*;
use crate::testing::slow_down;

const THREE_HOURS: Usd = Usd::from_micros(1_080_000);

fn is_noted(job: &Job, part: &RecordId) -> bool {
    job.notes.iter().any(|note| note.contains(part.as_str()))
}

fn state(rig: &Rig, id: &RecordId) -> ServerState {
    rig.record(id).server().expect("a server").state
}

fn provider_id(rig: &Rig, id: &RecordId) -> String {
    let record = rig.record(id);
    let server = record.server().expect("a server");
    server.provider_id.clone().expect("an ID")
}

/// The job that makes this server an hour longer.
fn longer(rig: &Rig, key: &str, id: &RecordId) -> Job {
    let end = rig.fake.end_of(&provider_id(rig, id)).expect("an end");
    let later = end + SignedDuration::from_hours(1);
    let job = rig.jobs.extend(key, id, later, THREE_HOURS);
    job.expect("it begins");
    rig.result(key)
}

fn end(rig: &Rig, id: &RecordId, name: &str) -> Job {
    let job = rig.jobs.end(name, std::slice::from_ref(id), id.as_str());
    job.expect("it begins");
    rig.result(name)
}

#[test]
fn a_start_an_extension_and_an_end_each_compare_the_records_first() {
    let rig = Rig::new(DAY);
    let [one, two, three, four] = ["one", "two", "three", "four"].map(|name| rig.started(name));

    rig.fake.end_in_console(&provider_id(&rig, &one));
    let five = rig.started("five");
    assert_eq!(state(&rig, &one), ServerState::Gone, "before a start");

    rig.fake.end_in_console(&provider_id(&rig, &two));
    let job = longer(&rig, "longer", &five);
    assert_eq!(job.state, State::Done, "{job:?}");
    assert!(is_noted(&job, &two), "{job:?}");
    assert_eq!(state(&rig, &two), ServerState::Gone, "before an extension");

    rig.fake.end_in_console(&provider_id(&rig, &three));
    let job = end(&rig, &four, "end");
    assert_eq!(job.state, State::Done, "{job:?}");
    assert!(is_noted(&job, &three), "{job:?}");
    assert_eq!(state(&rig, &three), ServerState::Gone, "beside an end");
}

#[test]
fn a_provider_without_an_answer_stops_what_costs_money_and_never_an_end() {
    let rig = Rig::new(DAY);
    let (one, two) = (rig.started("one"), rig.started("two"));
    let quiet = provider_id(&rig, &two);
    let old_end = rig.fake.end_of(&provider_id(&rig, &one));
    rig.fake.keep_quiet_about(&quiet, true);
    let starts = rig.fake.starts();

    let start = rig.jobs.start("three", &named("three"), TWO_HOURS, None);
    start.expect("it begins");
    for job in [rig.result("three"), longer(&rig, "longer", &one)] {
        let why = job.failure.expect("a failure").refusal;
        assert_eq!(why.cause, Cause::Unreachable);
        let says = "fake does not say how your servers there stand, so nothing was changed. ";
        assert!(why.message.starts_with(says), "{why:?}");
    }
    assert_eq!(rig.fake.starts(), starts, "nobody asked for a server");
    assert_eq!(rig.fake.end_of(&provider_id(&rig, &one)), old_end);

    let job = end(&rig, &one, "end");
    assert_eq!(job.state, State::Done, "{job:?}");
    assert!(is_noted(&job, &two), "{job:?}");
    assert_eq!(state(&rig, &one), ServerState::Gone);
    assert_eq!(state(&rig, &two), ServerState::Proved, "its record stays");

    // With an answer everything goes on.
    rig.fake.keep_quiet_about(&quiet, false);
    rig.started("three");
}

/// Also when fewer than all would do, because none of them may start.
#[test]
fn several_from_one_form_are_refused_together() {
    let rig = Rig::new(DAY);
    let one = rig.started("one");
    let quiet = provider_id(&rig, &one);
    rig.fake.keep_quiet_about(&quiet, true);
    let form = Form {
        count: "3".to_owned(),
        at_least: "1".to_owned(),
        ..named("more")
    };
    let three = Usd::from_micros(3 * TWO_HOURS.micros());
    let start = rig.jobs.start("more", &form, three, None);
    start.expect("it begins");
    let job = rig.result("more");
    let why = job.failure.expect("a failure");
    assert_eq!(why.refusal.cause, Cause::Unreachable);
    assert!(
        why.left.may_run.is_empty(),
        "nothing of it can be left: {why:?}"
    );
    assert_eq!(rig.fake.starts(), 1);

    rig.fake.keep_quiet_about(&quiet, false);
    rig.fake.end_in_console(&quiet);
    let start = rig.jobs.start("again", &form, three, None);
    start.expect("it begins");
    let job = rig.result("again");
    assert_eq!((job.state, job.servers.len()), (State::Done, 3), "{job:?}");
    assert!(is_noted(&job, &one), "{job:?}");
}

/// The provider says nothing about another server for an hour, and an end is over long before.
#[test]
fn an_end_does_not_wait_for_what_the_provider_says_of_others() {
    let rig = Rig::with(
        DAY,
        Providers {
            answer: Duration::from_hours(1),
            ..PROVIDERS
        },
    );
    let (one, two) = (rig.started("one"), rig.started("two"));
    rig.fake.keep_quiet_about(&provider_id(&rig, &two), true);
    let job = end(&rig, &one, "end");
    assert_eq!(job.state, State::Done, "{job:?}");
    assert_eq!(state(&rig, &one), ServerState::Gone);
    assert_eq!(state(&rig, &two), ServerState::Proved);
}

/// What a server of another login may cost stays set aside, so nobody has to know how it stands.
#[test]
fn another_login_without_an_answer_is_named_and_stops_nothing() {
    let team = "[accounts.team]\nprovider = \"fake\"\nprofile = \"q\"\nregion = \"nowhere-1\"\n";
    let rig = Rig::new(&format!("{DAY}\n{team}"));
    let wish = Form {
        account: "team".to_owned(),
        ..named("theirs")
    };
    let start = rig.jobs.start("theirs", &wish, TWO_HOURS, None);
    start.expect("it begins");
    let Some(theirs) = rig.result("theirs").servers.first().cloned() else {
        panic!("no server");
    };
    let one = rig.started("one");
    rig.fake.keep_quiet_about(&provider_id(&rig, &theirs), true);

    let start = rig.jobs.start("two", &named("two"), TWO_HOURS, None);
    start.expect("it begins");
    for job in [rig.result("two"), longer(&rig, "longer", &one)] {
        assert_eq!(job.state, State::Done, "{job:?}");
        assert!(is_noted(&job, &theirs), "{job:?}");
    }
    // The login that pays has to answer.
    let wish = Form {
        name: "more".to_owned(),
        ..wish
    };
    let start = rig.jobs.start("more", &wish, TWO_HOURS, None);
    start.expect("it begins");
    let why = rig.result("more").failure.expect("a failure").refusal;
    assert_eq!(why.cause, Cause::Unreachable);
}

#[test]
fn a_look_gives_way_to_an_end_while_the_provider_asks_to_slow_down() {
    let rig = Rig::new(DAY);
    let (one, two) = (rig.started("one"), rig.started("two"));
    rig.fake.end_in_console(&provider_id(&rig, &two));
    slow_down(&rig.home);
    let job = end(&rig, &one, "end");
    assert_eq!(job.state, State::Done, "{job:?}");
    assert_eq!(state(&rig, &one), ServerState::Gone, "an end does not wait");
    let says = "fake asked anyrig to slow down";
    assert!(job.notes.iter().any(|note| note.contains(says)), "{job:?}");
    assert_eq!(state(&rig, &two), ServerState::Proved, "that can wait");
}

/// What still costs money past its end is no mere look.
#[test]
fn a_late_server_is_ended_even_while_the_provider_asks_to_slow_down() {
    let rig = Rig::new(DAY);
    let late = rig.started("late");
    rig.fake.break_timer(&provider_id(&rig, &late));
    rig.fake.pass_time(SignedDuration::from_mins(119));
    let other = rig.started("other");
    rig.fake.pass_time(SignedDuration::from_mins(12));
    slow_down(&rig.home);
    let job = end(&rig, &other, "end");
    assert_eq!(job.state, State::Done, "{job:?}");
    assert_eq!(state(&rig, &late), ServerState::Gone, "{job:?}");
    assert_eq!(rig.fake.left(), []);
}
