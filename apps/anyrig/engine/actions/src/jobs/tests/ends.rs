//! Clouds that hold only some ends, and servers that ran although their start failed, as a screen shows them.

use anyrig_fake::{DISK_PRICE, HeldEnds};
use anyrig_types::words::price;

use super::*;
use crate::accounts::State as Ready;

fn several() -> Form {
    Form {
        count: "3".to_owned(),
        ..named("demo")
    }
}

/// The person reads the question for a while, and a full minute passes. No price rose.
#[test]
fn a_start_goes_on_when_a_minute_has_passed_since_it_was_seen() {
    for form in [named("demo"), several()] {
        let rig = Rig::new(DAY);
        rig.fake.hold_only(HeldEnds::DAILY);
        rig.fake.pass_time(SignedDuration::from_secs(40));
        let quote = rig.jobs.quote_start(&form).expect("a quote");
        rig.fake.pass_time(SignedDuration::from_secs(25));
        let start = rig.jobs.start("k", &form, quote.most, None);
        start.expect("it begins");
        let done = rig.result("k");
        assert_eq!(done.state, State::Done, "{done:?}");
        let end = |id| rig.record(id).server().and_then(|its| its.proved_end);
        let ends: Vec<_> = done.servers.iter().map(end).collect();
        let full = "2026-01-01T02:01:00Z".parse().ok();
        assert_eq!(ends, vec![full; done.servers.len()]);

        // One that did rise is still refused.
        let quote = rig.jobs.quote_start(&form).expect("a quote");
        rig.fake.raise_price();
        let start = rig.jobs.start("dear", &form, quote.most, None);
        start.expect("it begins");
        let why = rig.result("dear").failure.expect("a failure").refusal;
        assert!(why.message.contains("rose since you saw it"), "{why:?}");
    }
}

#[test]
fn a_time_that_the_cloud_cannot_hold_is_refused_in_the_form() {
    let rig = Rig::new(DAY);
    rig.fake.hold_only(HeldEnds::DAILY);
    for form in [named("demo"), several()] {
        let form = Form {
            time: "24h".to_owned(),
            ..form
        };
        let wrong = rig.jobs.quote_start(&form).expect_err("too far");
        assert_eq!(wrong.refusal.cause, Cause::Usage);
        assert!(wrong.refusal.message.contains("more than 23h"), "{wrong:?}");
    }
}

/// Here money always reaches a little further than the proved end, also when nobody asked for a later one.
#[test]
fn an_extension_that_was_refused_names_only_the_end_that_can_be_true() {
    let rig = Rig::new(DAY);
    rig.fake.hold_only(HeldEnds::HOURLY);
    let id = rig.started("demo");
    let server = rig.record(&id).server().cloned().expect("a server");
    assert!(server.proved_end < Some(server.reserved_end));
    let quote = rig.jobs.quote_extension(&id, "1h").expect("a quote");
    let less = Usd::from_micros(quote.most.micros() - 1);
    let job = rig.jobs.extend("dear", &id, quote.end, less);
    job.expect("it begins");
    let says = rig.result("dear").failure.expect("a failure").left.says;
    assert!(says.contains("runs on and costs money until"), "{says}");

    let provider_id = server.provider_id.expect("an ID");
    rig.fake.refuse_next_move(&provider_id);
    let job = rig.jobs.extend("no", &id, quote.end, quote.most);
    job.expect("it begins");
    let says = rig.result("no").failure.expect("a failure").left.says;
    assert!(says.contains("or at the new one"), "{says}");
}

#[test]
fn a_start_that_ran_and_was_taken_back_is_not_called_one_that_never_was() {
    let rig = Rig::new(DAY);
    let taken = Trouble::TakenBack { minutes: 2 };
    rig.fake.make_trouble(Operation::Start, taken);
    let start = rig.jobs.start("k", &named("demo"), TWO_HOURS, None);
    start.expect("it begins");
    let left = rig.result("k").failure.expect("a failure").left;
    let gone = "The provider says that the server is gone again.";
    assert_eq!((left.says.as_str(), left.may_run.len()), (gone, 0));
}

#[test]
fn what_stays_after_the_end_is_said_before_a_person_agrees() {
    let rig = Rig::new(DAY);
    let after = |form: &Form| {
        let all = rig.jobs.quote_start(form).expect("a quote").all;
        let mut all = all.into_iter();
        let line = all.find(|fact| fact.name == "After its end");
        line.map(|fact| fact.value)
    };
    assert_eq!(after(&named("demo")), None);
    rig.fake.let_disks_stay();
    rig.fake.tell_what_stays();
    let one = after(&named("demo")).expect("said");
    assert!(
        one.starts_with(&format!("{} for what", price(DISK_PRICE))),
        "{one}"
    );
    let three = after(&several()).expect("said");
    let together = price(Usd::from_micros(3 * DISK_PRICE.micros()));
    assert!(
        three.starts_with(&format!("{together} for all 3")),
        "{three}"
    );
}

/// A try asks for an end that the cloud takes, or it would call every account of that cloud not ready.
#[test]
fn an_account_is_tried_with_an_end_that_its_cloud_holds() {
    for limits in [HeldEnds::DAILY, HeldEnds::HOURLY] {
        let rig = Rig::new(DAY);
        rig.fake.hold_only(limits);
        let checked = rig.jobs.accounts().expect("an answer").remove(0);
        let its = (checked.state, checked.may_start);
        assert_eq!(its, (Ready::Ready, Some(true)), "{checked:?}");
    }
}
