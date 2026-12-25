//! The kept lists, and a form that leaves the place to anyrig.

use anyrig_fake::{ELSEWHERE, OFF, REGION};
use anyrig_types::server::Capacity;

use super::*;
use crate::jobs::{JobSearch, Paid, PriceSearch, RegionSearch};

/// Fifty dollars a day, so that no cap decides.
const MUCH: &str = "caps.day = 50";

fn open(need: &str) -> Form {
    Form {
        account: "any".to_owned(),
        server_type: need.to_owned(),
        time: "1h".to_owned(),
        ..Form::default()
    }
}

#[test]
fn a_new_list_asks_nobody_and_an_old_one_stays_when_nobody_answers() {
    let rig = Rig::new(MUCH);
    let types = |refresh| {
        let search = Search {
            refresh,
            ..Search::default()
        };
        rig.jobs.types(&search).expect("a list")
    };
    assert!(types(false).asked[0].is_fresh);
    rig.fake.make_trouble(Operation::Offers, Trouble::Offline);
    assert_eq!(types(false).asked[0].problem, None, "nobody was asked");
    let old = types(true);
    assert_eq!(old.types.len(), 1);
    let why = old.asked[0].problem.as_ref().expect("nobody answered");
    assert_eq!(why.cause, Cause::Unreachable);
    // The provider answers again, and a list with a problem is asked for anew.
    assert_eq!(types(false).asked[0].problem, None);

    rig.fake.pass_time(SignedDuration::from_hours(25));
    rig.fake.make_trouble(Operation::Offers, Trouble::Offline);
    let old = types(false);
    assert!(
        !old.asked[0].is_fresh && old.types[0].old.is_some(),
        "{old:?}"
    );
}

#[test]
fn every_region_that_is_on_is_looked_into_and_the_others_are_named() {
    let rig = Rig::new(MUCH);
    rig.fake.open_market();
    let search = |region: &str| Search {
        region: region.to_owned(),
        ..Search::default()
    };
    let all = rig.jobs.types(&search("any")).expect("a list");
    let regions: Vec<_> = all.types.iter().map(|one| one.region.as_str()).collect();
    assert!(regions.contains(&REGION) && regions.contains(&ELSEWHERE));
    let off = all
        .asked
        .iter()
        .find(|one| one.region.as_deref() == Some(OFF));
    let why = off.and_then(|one| one.problem.as_ref()).expect("a reason");
    assert_eq!(why.cause, Cause::WrongRegion);
    let spot = all.types.iter().find(|one| one.capacity == Capacity::Spot);
    let spot = spot.expect("a Spot price");
    assert!(spot.price_now() < spot.price_per_hour);
    assert!(spot.price.contains("set aside"), "{}", spot.price);

    let known = rig.jobs.regions(&RegionSearch::default()).expect("regions");
    let its = |name: &str| known.regions.iter().find(|one| one.name == name);
    assert_eq!(its(ELSEWHERE).expect("a region").types, Some(2));
    assert_eq!(its(OFF).expect("a region").types, None);

    let search = PriceSearch {
        what: TYPE.to_owned(),
        ..PriceSearch::default()
    };
    let past = rig.jobs.prices(&search).expect("the past").prices.remove(0);
    assert!(past.lowest < past.highest, "{past:?}");
    assert!(past.line.iter().flatten().count() > 25, "{past:?}");
}

#[test]
fn a_choice_changes_nothing_and_a_start_takes_exactly_what_was_shown() {
    let rig = Rig::new(MUCH);
    rig.fake.rent_more_types();
    let search = JobSearch {
        need: "cpus=32,mem=64G".to_owned(),
        account: "any".to_owned(),
        time: "1h".to_owned(),
        capacity: Paid::Any,
        ..JobSearch::default()
    };
    let chosen = rig.jobs.choose(&search).expect("a choice");
    assert_eq!(chosen.machine.server_type.as_deref(), Some("c7g.8xlarge"));
    assert_eq!(rig.fake.starts(), 0);
    let records = Store::open(&rig.home).and_then(|store| store.list(false));
    assert!(records.expect("read").sound.is_empty());

    let form = open("cpus=32,mem=64G");
    // Only a quote chooses.
    let early = rig.jobs.start("early", &form, TWO_HOURS, None);
    assert_eq!(early.expect_err("it is open").refusal.cause, Cause::Usage);
    let quote = rig.jobs.quote_start(&form).expect("a quote");
    let filled = quote.form.expect("the whole form");
    assert_eq!(
        (filled.account.as_str(), filled.server_type.as_str()),
        ("work", "c7g.8xlarge")
    );
    let reason = quote.chosen.expect("a reason").reason;
    assert_eq!(quote.all[0].value, reason);
    rig.jobs
        .start("k", &filled, quote.most, None)
        .expect("it begins");
    let done = rig.result("k");
    assert_eq!(done.state, State::Done, "{done:?}");
    let store = Store::open(&rig.home).expect("a store");
    let kept = store.choice(&done.servers[0]).expect("read");
    assert_eq!(kept, Some(reason));
    // A form that names everything has no reason.
    let quote = rig.jobs.quote_start(&named("demo")).expect("a quote");
    assert!(quote.chosen.is_none() && quote.form.is_none());
}

#[test]
fn a_start_that_fails_takes_no_other_machine_and_names_the_next_best() {
    let rig = Rig::new(MUCH);
    rig.fake.rent_more_types();
    let form = Form {
        name: "loom bench".to_owned(),
        max_usd: "5".to_owned(),
        ..open("cpus=32,mem=64G")
    };
    let quote = rig.jobs.quote_start(&form).expect("a quote");
    let filled = quote.form.expect("the whole form");
    rig.fake.make_trouble(Operation::Start, Trouble::NoCapacity);
    let begun = rig.jobs.start("k", &filled, quote.most, None);
    begun.expect("it begins");
    let failed = rig.result("k").failure.expect("it failed");
    // The command asks for all that this start was asked for.
    for part in [
        "--type c7a.8xlarge",
        "--max-usd 5.00",
        "--name 'loom bench'",
    ] {
        assert!(failed.refusal.fix.contains(part), "{part}: {failed:?}");
    }
    assert_eq!(rig.fake.starts(), 0);

    // The price rises between the question and the yes.
    let quote = rig.jobs.quote_start(&open("cpus=32,mem=64G"));
    let quote = quote.expect("a quote");
    rig.fake.raise_price();
    let filled = quote.form.expect("the whole form");
    let begun = rig.jobs.start("dear", &filled, quote.most, None);
    begun.expect("it begins");
    assert_eq!(rig.result("dear").state, State::Failed);
    assert_eq!(rig.fake.starts(), 0);
}

/// What every start is refused for is no price that rose, so the choice says it itself.
#[test]
fn a_choice_for_longer_than_a_server_may_run_is_refused_as_its_start_would_be() {
    let rig = Rig::new("caps.day = 50\ncaps.hours = 2");
    let mut search = JobSearch {
        need: "cpus=1".to_owned(),
        account: "any".to_owned(),
        time: "3h".to_owned(),
        ..JobSearch::default()
    };
    let refusal = rig.jobs.choose(&search).expect_err("too long").refusal;
    assert_eq!(refusal.cause, Cause::CapReached);
    assert!(refusal.message.contains("caps.hours"), "{refusal:?}");
    search.time = "2h".to_owned();
    rig.jobs.choose(&search).expect("a choice");
}
