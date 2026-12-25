//! Several servers from one form.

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
