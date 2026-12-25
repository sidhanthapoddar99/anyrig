//! Several servers from one form.

use anyrig_store::Store;
use anyrig_types::cause::Cause;

use super::{Rig, State, TWO_HOURS, named};
use crate::form::{Field, Form};

fn several(count: &str, at_least: &str) -> Form {
    Form {
        count: count.to_owned(),
        at_least: at_least.to_owned(),
        ..named("demo")
    }
}

#[test]
fn a_form_asks_for_as_many_as_have_room_or_says_that_all_have_none() {
    // Two of them cost $1.44.
    let rig = Rig::new("caps.day = 2");
    let one = rig.jobs.quote_start(&named("demo")).expect("a quote");
    assert_eq!((one.asks.as_str(), one.note), ("Start this server?", None));

    let wrong = rig
        .jobs
        .quote_start(&several("3", ""))
        .expect_err("no room");
    assert_eq!(
        (wrong.field, wrong.refusal.cause),
        (Some(Field::Count), Cause::CapReached)
    );
    let form = several("3", "2");
    let quote = rig.jobs.quote_start(&form).expect("room for two");
    assert_eq!(quote.asks, "Start 2 servers?");
    assert_eq!(quote.most.micros(), 2 * TWO_HOURS.micros());
    assert_eq!(quote.facts[0].value, "$0.72/h for both");
    let note = quote.note.expect("not all have room");
    assert!(note.starts_with("There is room for 2 of 3."), "{note}");
    assert_eq!(rig.fake.starts(), 0);

    let started = rig.jobs.start("k", &form, quote.most, None);
    started.expect("it begins");
    let done = rig.result("k");
    assert_eq!((done.state, done.servers.len()), (State::Done, 2));
    assert_eq!(rig.fake.starts(), 2);
    let names = done.servers.iter().map(|id| rig.record(id).name);
    assert_eq!(names.collect::<Vec<_>>(), ["demo-1", "demo-2"]);
}

/// It is said before anybody agrees, and before a cap counts anything for it.
#[test]
fn a_provider_that_lets_one_run_at_a_time_gets_no_group() {
    let rig = Rig::new("caps.day = 10");
    rig.fake.limit(1, 4, 10, 12);
    for at_least in ["", "1"] {
        let wrong = rig.jobs.quote_start(&several("2", at_least));
        let wrong = wrong.expect_err("never two");
        assert_eq!(
            (wrong.field, wrong.refusal.cause),
            (Some(Field::Count), Cause::QuotaFull)
        );
        let key = format!("k{at_least}");
        let started = rig
            .jobs
            .start(&key, &several("2", at_least), TWO_HOURS, None);
        started.expect("it begins");
        assert_eq!(rig.result(&key).state, State::Failed);
    }
    assert_eq!(rig.fake.starts(), 0);
    let records = Store::open(&rig.home).expect("a database");
    let records = records.list(false).expect("read");
    assert!(records.sound.is_empty(), "no money was set aside");
    let quote = rig.jobs.quote_start(&several("1", ""));
    quote.expect("one has its place");
}
