//! The pages about money, with a real engine and the fake provider behind them.

use anyrig_actions::jobs::Asking;
use anyrig_fake::{Operation, Trouble};
use anyrig_inventory::view::Notice;
use anyrig_money::{Idle, Report, ReportRow};
use anyrig_types::money::Usd;
use crossterm::event::KeyCode::{BackTab, Down, Enter, Esc, Tab};
use jiff::SignedDuration;

use super::{bench::Bench, samples, stage::Stage};
use crate::app::{
    edit::Dialog,
    work::{Answer, Ask},
};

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
    bench
        .fake
        .make_trouble(Operation::KeptPrice, Trouble::NoPrice);
    bench.keys("r");
    bench.stage.shows("snapshot");
    bench.stage.shows("not known");
    bench.stage.shows("Not priced");
    // Its price is known the next time: five begun GiB at $0.05 each.
    bench.a_while_later();
    bench.keys("r");
    bench.stage.shows("$0.25");
    assert!(!bench.stage.text().contains("Not priced"));
    bench.key(Down);
    bench.key(Enter);
    bench.stage.shows(&id);
    bench.keys("x");
    assert!(bench.stage.app.dialog.is_none(), "nothing ends here");
}

#[test]
fn the_report_adds_up_what_ran_and_asks_no_provider() {
    let bench = Bench::new(SIZE, "spending/reports");
    bench
        .stage
        .shows("Nothing ran and nothing was kept this month.");
    assert_eq!(bench.asked, [Ask::Reports]);
    assert_eq!(bench.fake.bill_questions(), 0);
}

/// Which server was the most idle: the person sorts by it, and one that nobody saw is never at zero.
#[test]
fn the_servers_of_a_report_can_be_sorted_by_their_idle_time() {
    let row = |name: &str, dollars: u64, idle: Option<u64>| ReportRow {
        waiting: None,
        name: name.to_owned(),
        servers: 1,
        seconds: 36_000,
        cost: Usd::from_micros(dollars * 1_000_000),
        idle: idle.map(|hours| Idle {
            seconds: hours * 3600,
            time_words: format!("at least {hours}h 00m"),
            cost_words: format!("{hours} compute units"),
            ..Idle::default()
        }),
        ..ReportRow::default()
    };
    let now = samples::now();
    let report = |by: &str, rows| Report {
        from: now,
        to: now,
        zone: "UTC".to_owned(),
        by: by.to_owned(),
        rows,
        total: row("All together", 6, Some(7)),
        at_least: false,
    };
    let servers = vec![
        row("dark", 3, None),
        row("little", 2, Some(2)),
        row("most", 1, Some(5)),
    ];
    let all = vec![
        report("project", vec![row("loom", 6, Some(7))]),
        report("server", servers),
    ];
    let mut stage = Stage::new(samples::full(), (160, 50), "spending/reports");
    stage.hears(Answer::Reports(Ok(all)));
    stage.shows("at least 7h 00m, for 7 compute units");
    let order = |stage: &Stage| {
        let text = stage.text();
        let mut all =
            ["dark", "little", "most"].map(|name| (text.find(name).expect("a row"), name));
        all.sort_unstable();
        all.map(|(_, name)| name)
    };
    assert_eq!(
        order(&stage),
        ["dark", "little", "most"],
        "as the engine says"
    );
    // Each press goes on to the next column.
    let mut presses = 0;
    while !stage.has("by idle ↓") {
        assert!(presses < 9, "no order by the idle time");
        stage.keys("s");
        presses += 1;
    }
    assert_eq!(order(&stage), ["most", "little", "dark"]);
    stage.shows("not known");
}

#[test]
fn a_few_notices_stand_first_and_all_of_them_with_the_problems() {
    let mut snapshot = samples::full();
    let notice = |number: usize| Notice {
        id: format!("n{number}"),
        message: format!("Thing {number} waits"),
        fix: format!("Do {number}"),
        account: None,
        server: None,
        page: None,
        since: None,
    };
    snapshot.notices = (1..=5).map(notice).collect();
    let first = Stage::new(snapshot.clone(), (140, 60), "overview");
    first.shows("Thing 3 waits.");
    first.shows("2 more stand under Health, Problems.");
    assert!(!first.has("Thing 4"));
    let all = Stage::new(snapshot, (140, 60), "health/problems");
    all.shows("Thing 5 waits.");
    all.shows("Do 5");
    assert!(!all.has("more stand"));
}
