//! The pages about money, with a real engine and the fake provider behind them.

use anyrig_actions::jobs::Asking;
use anyrig_fake::{Operation, Trouble};
use anyrig_types::money::Usd;
use crossterm::event::KeyCode::{BackTab, Down, Enter, Esc, Tab};
use jiff::SignedDuration;

use super::bench::Bench;
use crate::app::{edit::Dialog, work::Ask};

const SIZE: (u16, u16) = (140, 45);

/// No provider is paid because somebody opened a page or pressed a key once.
#[test]
fn a_bill_that_costs_money_is_asked_for_only_after_a_yes() {
    let mut bench = Bench::new(SIZE, "spending/bill");
    assert_eq!(bench.asked, [Ask::Bills(Asking::Kept, Usd::ZERO)]);
    bench.stage.shows("not asked");
    bench.keys("r");
    assert!(matches!(bench.stage.app.dialog, Some(Dialog::Pay(_))));
    bench.stage.shows("up to $0.04");
    bench.key(Esc);
    assert!(bench.stage.app.dialog.is_none());
    bench.keys("r");
    // Enter is no yes, because a second press would come through by accident.
    bench.key(Enter);
    assert_eq!(bench.fake.bill_questions(), 0);
    bench.keys("y");
    assert_eq!(bench.fake.bill_questions(), 2, "one for each account");
    bench.stage.shows("not final");
    // Coming back asks nobody again.
    bench.key(Tab);
    bench.key(BackTab);
    assert_eq!(bench.fake.bill_questions(), 2);
}

#[test]
fn a_bill_without_the_tag_never_looks_like_a_bill_of_nothing() {
    let mut bench = Bench::new(SIZE, "spending/bill");
    bench.started("ours");
    bench.fake.pass_time(SignedDuration::from_hours(1));
    for _ in 0..2 {
        bench.fake.make_trouble(Operation::Bill, Trouble::TagsOff);
    }
    bench.look();
    while bench.stage.app.dialog.is_some() {
        bench.key(Esc);
    }
    bench.keys("ry");
    bench.stage.shows("tag not on");
    bench.stage.shows("—");
    bench.key(Enter);
    bench.stage.shows("To fix it: ");
}

#[test]
fn units_stand_with_their_rate_and_an_unknown_worth_has_no_dollars() {
    let mut bench = Bench::new(SIZE, "spending/credits");
    assert_eq!(bench.asked, [Ask::Credits(Asking::IfOld)]);
    bench.fake.pay_in_units(1_520_000);
    bench.keys("r");
    assert_eq!(bench.asked.last(), Some(&Ask::Credits(Asking::Again)));
    for words in ["1,520 compute units", "$152.00", "40 AKT", "Startup credit"] {
        bench.stage.shows(words);
    }
    assert_eq!(bench.fake.bill_questions(), 0);
}

#[test]
fn what_costs_money_without_a_server_is_there_with_what_nobody_knows() {
    let mut bench = Bench::new(SIZE, "spending/still-billing");
    bench.stage.shows("Nothing beside servers was seen");
    let id = bench.fake.keep_snapshot(5_000_000_000);
    bench.a_while_later();
    bench.keys("r");
    bench.stage.shows("snapshot");
    bench.stage.shows("not known");
    bench.stage.shows("Not priced");
    bench.key(Down);
    bench.key(Enter);
    bench.stage.shows(&id);
    bench.keys("x");
    assert!(bench.stage.app.dialog.is_none(), "nothing ends here");
}

#[test]
fn the_report_adds_up_what_ran_and_asks_no_provider() {
    let bench = Bench::new(SIZE, "spending/reports");
    bench.stage.shows("Nothing ran this month.");
    assert_eq!(bench.asked, [Ask::Reports]);
    assert_eq!(bench.fake.bill_questions(), 0);
}
