//! What the account's quotas and reservations change about a start.

use super::*;
use crate::{reserved::Covered, start::Rental};

fn a_second_goes_by(rig: &Rig) {
    rig.fake.pass_time(SignedDuration::from_secs(1));
}

fn fact<'a>(quote: &'a super::super::StartQuote, name: &str) -> Option<&'a str> {
    let mut all = quote.all.iter();
    all.find(|fact| fact.name == name)
        .map(|fact| fact.value.as_str())
}

fn covered_of(quote: &super::super::StartQuote) -> Covered {
    match &quote.plan {
        Rental::One(one) => one.beforehand.covered,
        Rental::Several(all) => all.beforehand.covered,
    }
}

#[test]
fn a_full_quota_refuses_before_the_provider_is_asked_for_a_server() {
    let rig = Rig::new(DAY);
    rig.fake.rent_more_types();
    rig.fake.set_quota(TYPE, 1);
    rig.fake.count();
    let quote = rig.jobs.quote_start(&named("one")).expect("a quote");
    assert_eq!(fact(&quote, "Quota"), Some("there is room for 1 of them"));
    a_second_goes_by(&rig);
    let one = rig.started("one");
    a_second_goes_by(&rig);
    // The answer of a moment ago does not have the first server, and it counts all the same.
    let asked = rig.fake.calls(Operation::Start);
    let wrong = rig.jobs.quote_start(&named("two")).expect_err("full");
    assert_eq!(wrong.refusal.cause, Cause::QuotaFull);
    assert_eq!(wrong.field, Some(Field::ServerType));
    let says = &wrong.refusal.message;
    assert!(says.contains("1 of 1 servers are used"), "{says}");
    let fix = &wrong.refusal.fix;
    assert!(fix.contains("sk the provider for more"), "{fix}");
    // A start that nobody quoted is refused the same way, and it leaves nothing behind.
    let job = rig.jobs.start("k", &named("two"), TWO_HOURS, None);
    job.expect("it begins");
    let done = rig.result("k");
    let why = done.failure.expect("refused").refusal;
    assert_eq!(why.cause, Cause::QuotaFull);
    assert_eq!(rig.fake.calls(Operation::Start), asked);
    assert_eq!(rig.fake.starts(), 1);

    // The answer of a moment ago says that it is full, and by now there is room again.
    rig.jobs.end("e", &[one], "one").expect("it begins");
    assert_eq!(rig.result("e").state, State::Done);
    let quote = rig.jobs.quote_start(&named("two")).expect("a quote");
    assert_eq!(fact(&quote, "Quota"), Some("there is room for 1 of them"));
}

#[test]
fn quotas_that_nobody_can_read_stop_nothing() {
    let rig = Rig::new(DAY);
    rig.fake.hide_quotas();
    rig.fake.hide_reservations();
    let quote = rig.jobs.quote_start(&named("demo")).expect("a quote");
    let says = fact(&quote, "Quota").expect("it is said");
    assert!(
        says.starts_with("not known, so the provider decides"),
        "{says}"
    );
    assert_eq!(covered_of(&quote), Covered::NotKnown);
    rig.started("demo");
    assert_eq!(rig.fake.starts(), 1);
}

/// A discount can go to another server of the company at any moment, so no cap ever counts on it.
#[test]
fn what_is_paid_already_is_said_and_changes_no_cost() {
    let rig = Rig::new(DAY);
    let plain = rig.jobs.quote_start(&named("demo")).expect("a quote");
    assert_eq!(fact(&plain, "Paid already"), None);

    let rig = Rig::new(DAY);
    let place = (Some(1), Some(0));
    rig.fake
        .reserve("capacity reservation", Some(TYPE), place, None);
    let quote = rig.jobs.quote_start(&named("demo")).expect("a quote");
    assert_eq!(covered_of(&quote), Covered::Yes);
    let says = fact(&quote, "Paid already").expect("it is said");
    assert!(says.contains("reserved-1"), "{says}");
    assert_eq!((quote.most, &quote.facts), (plain.most, &plain.facts));
}

/// The answer of a moment ago still has the place, and a server of this computer stands on it.
#[test]
fn a_free_place_is_said_once() {
    let rig = Rig::new(DAY);
    let place = (Some(1), Some(0));
    rig.fake
        .reserve("capacity reservation", Some(TYPE), place, None);
    let covered = |name| {
        let quote = rig.jobs.quote_start(&named(name)).expect("a quote");
        covered_of(&quote)
    };
    assert_eq!(covered("one"), Covered::Yes);
    a_second_goes_by(&rig);
    rig.started("one");
    assert_eq!(covered("two"), Covered::No);
}
