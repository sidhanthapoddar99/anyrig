//! Asking about money goes beside the work, and never without a yes to its price.

use anyrig_fake::PRICE_OF_ASKING;

use super::*;
use crate::jobs::{Asking, BillSearch, CreditSearch};

const DAY: &str = "caps.day = 10";

fn asked(ask: Asking, agreed: Usd) -> BillSearch {
    BillSearch {
        ask,
        agreed,
        ..BillSearch::default()
    }
}

#[test]
fn a_bill_that_costs_more_than_somebody_agreed_to_is_not_asked_for() {
    let rig = Rig::new(DAY);
    let less = Usd::from_micros(PRICE_OF_ASKING.micros() - 1);
    for (ask, agreed) in [
        (Asking::Again, less),
        (Asking::IfOld, less),
        (Asking::Again, Usd::ZERO),
    ] {
        let why = rig.jobs.bills(&asked(ask, agreed)).expect_err("refused");
        assert_eq!(why.cause, Cause::Usage);
        assert!(why.message.contains("$0.02"), "{why:?}");
    }
    assert_eq!(rig.fake.bill_questions(), 0);
    let kept = rig.jobs.bills(&asked(Asking::Kept, Usd::ZERO));
    assert_eq!(kept.expect("what is kept").asked_for, Usd::ZERO);

    let told = rig.jobs.bills(&asked(Asking::IfOld, PRICE_OF_ASKING));
    let told = told.expect("a bill");
    assert_eq!(
        (rig.fake.bill_questions(), told.asked_for),
        (1, PRICE_OF_ASKING)
    );
    // It is new enough now, so the same question costs nothing and needs no yes.
    let again = rig.jobs.bills(&asked(Asking::IfOld, Usd::ZERO));
    assert_eq!(again.expect("the kept one").due_question, Usd::ZERO);
    // To ask again costs as much as before, however new the kept one is.
    let again = rig.jobs.bills(&asked(Asking::Again, Usd::ZERO));
    assert_eq!(again.expect_err("refused").cause, Cause::Usage);
    assert_eq!(rig.fake.bill_questions(), 1);
}

/// A provider that never answers about its bill holds up no start and no end.
#[test]
fn an_end_never_waits_for_a_bill() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    rig.fake.count();
    rig.fake
        .make_trouble(Operation::Bill, Trouble::NeverAnswers);
    let jobs = rig.jobs.clone();
    let bill = thread::spawn(move || jobs.bills(&asked(Asking::Again, PRICE_OF_ASKING)));
    let began = Instant::now();
    while rig.fake.calls(Operation::Bill) == 0 {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "it never went out"
        );
        thread::sleep(Duration::from_millis(5));
    }
    rig.jobs.end("e", &[id], "demo").expect("it begins");
    assert_eq!(rig.result("e").state, State::Done);
    rig.started("next");
    assert!(!bill.is_finished(), "the bill still has no answer");
}

/// Whoever has a large credit still has the cap that they set.
#[test]
fn a_bill_and_a_credit_open_no_room_in_a_cap() {
    // Room for one server of two hours, which is $0.72, and not for two.
    let rig = Rig::new("caps.day = 1");
    rig.started("one");
    rig.fake.give_credit(Usd::from_micros(5_000_000_000), None);
    let credits = rig.jobs.credits(CreditSearch { ask: Asking::Again });
    let credits = credits.expect("credits");
    assert!(credits.accounts[0].read_at.is_some());
    let bill = rig.jobs.bills(&asked(Asking::Again, PRICE_OF_ASKING));
    assert!(bill.expect("a bill").accounts[0].billed.is_some());
    let start = rig.jobs.start("two", &named("two"), TWO_HOURS, None);
    start.expect("it begins");
    let two = rig.result("two");
    assert_eq!(two.state, State::Failed, "{two:?}");
    let why = two.failure.expect("why").refusal;
    assert_eq!(why.cause, Cause::CapReached);
}
