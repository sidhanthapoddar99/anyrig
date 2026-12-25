//! The bill beside the count: every difference has a name, and what nobody knows is never nothing.

use anyrig_base::{clock::Clock, random};
use anyrig_fake::{BILL_CREDIT, DISK_PRICE, Operation, PRICE, PRICE_OF_ASKING, TRAFFIC, Trouble};
use anyrig_money::{
    Ask, By, Comparison, Format, Month, Name, Net, Report, Rows, Sort, State, export, fetch::How,
};
use anyrig_store::money::KeptLine;
use anyrig_types::{cause::Cause, id::RecordId, money::Usd};
use jiff::{Timestamp, tz::TimeZone};

use crate::rig::Rig;

fn month(text: &str) -> Month {
    text.parse().expect("a month")
}

fn signed(net: Net) -> i128 {
    let micros = i128::from(net.amount.micros());
    if net.is_less { -micros } else { micros }
}

/// Adds the comparison up by hand.
fn adds_up(one: &Comparison) {
    let billed = signed(one.billed.expect("a bill"));
    let difference = signed(one.difference.expect("a difference"));
    assert_eq!(i128::from(one.counted.micros()) + difference, billed);
    let gaps: i128 = one.gaps.iter().map(|gap| signed(gap.amount)).sum();
    assert_eq!(gaps, difference, "{:?}", one.gaps);
}

fn gap(one: &Comparison, name: Name) -> i128 {
    let its = one.gaps.iter().filter(|gap| gap.name == name);
    its.map(|gap| signed(gap.amount)).sum()
}

#[tokio::test]
async fn the_count_and_the_named_differences_add_up_to_the_bill() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.ran("two", 3);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    assert_eq!(one.state, State::NotFinal, "the month still runs");
    adds_up(&one);
    assert_eq!(gap(&one, Name::Traffic), 2 * i128::from(TRAFFIC.micros()));
    assert_eq!(gap(&one, Name::Credit), -i128::from(BILL_CREDIT.micros()));
    assert!(gap(&one, Name::Tax) > 0);
    assert_eq!(gap(&one, Name::NotExplained), 0, "{:?}", one.gaps);
}

#[tokio::test]
async fn what_somebody_else_started_is_in_no_number_of_ours() {
    let rig = Rig::new();
    rig.fake.start_by_hand("theirs");
    rig.ran("ours", 5);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    assert!(one.not_ours.is_some_and(|its| its > Usd::ZERO));
    assert_eq!(one.servers.len(), 1);
    adds_up(&one);
}

#[tokio::test]
async fn a_server_over_the_end_of_a_month_is_in_both() {
    let rig = Rig::new();
    rig.pass(31 * 24 - 2);
    rig.ran("late", 5);
    let (january, february) = (month("2026-01"), month("2026-02"));
    let counted = |of| rig.compared(of).counted.micros();
    let whole = 5 * anyrig_fake::PRICE.micros();
    assert_eq!(counted(january), 2 * anyrig_fake::PRICE.micros());
    assert_eq!(counted(january) + counted(february), whole);
    for of in [january, february] {
        rig.asked(of, How::IfOld).await.expect("asked");
        adds_up(&rig.compared(of));
    }
}

#[tokio::test]
async fn a_tag_that_is_not_on_is_no_bill_of_nothing() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.fake.make_trouble(Operation::Bill, Trouble::TagsOff);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    assert_eq!(one.state, State::TagNotOn);
    assert_eq!((one.billed, one.difference), (None, None));
    assert!(one.fix.is_some(), "it says how to switch it on");
}

#[tokio::test]
async fn a_failed_question_leaves_the_older_bill_and_costs_no_wrong_number() {
    let rig = Rig::new();
    rig.ran("one", 5);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let before = rig.compared(january);
    for trouble in [
        Trouble::LosesAPage,
        Trouble::BrokenAmount,
        Trouble::NotAllowed,
    ] {
        rig.pass(1);
        rig.fake.make_trouble(Operation::Bill, trouble);
        rig.asked(january, How::Again).await.expect_err("it fails");
        let now = rig.compared(january);
        assert_eq!((now.billed, now.read_at), (before.billed, before.read_at));
    }
    // Each question cost, whatever came of it.
    assert_eq!(paid(&rig).micros(), 4 * PRICE_OF_ASKING.micros());
}

/// What the questions of January cost.
fn paid(rig: &Rig) -> Usd {
    let (from, to) = month("2026-01").edges(&TimeZone::UTC).expect("a month");
    rig.store().cost_of_asking(from, to).expect("read")
}

#[tokio::test]
async fn before_anybody_asked_there_is_no_bill() {
    let rig = Rig::new();
    rig.ran("one", 5);
    let one = rig.compared(month("2026-01"));
    assert_eq!(one.state, State::NotAsked);
    assert_eq!((one.billed, one.difference), (None, None));
    assert_eq!(rig.fake.bill_questions(), 0);
}

#[tokio::test]
async fn two_that_ask_at_once_pay_once() {
    let rig = Rig::new();
    rig.ran("one", 5);
    let january = month("2026-01");
    let (one, two) = tokio::join!(
        rig.asked(january, How::IfOld),
        rig.asked(january, How::IfOld)
    );
    one.and(two).expect("both have an answer");
    assert_eq!(rig.fake.bill_questions(), 1);
    assert_eq!(paid(&rig), PRICE_OF_ASKING);
}

/// The answer is dated when it comes, so it is new enough for whoever asked again while it was on its way.
#[tokio::test]
async fn one_that_says_ask_again_later_takes_the_answer_that_it_waited_for() {
    let rig = Rig::new();
    rig.ran("one", 5);
    let january = month("2026-01");
    let first = rig.ask(How::Again);
    rig.pass(1);
    let second = rig.ask(How::Again);
    let (one, two) = tokio::join!(first.bill(january), second.bill(january));
    one.and(two).expect("both have an answer");
    assert_eq!(rig.fake.bill_questions(), 1);
}

#[tokio::test]
async fn a_clock_that_was_ahead_once_hides_no_later_bill() {
    let rig = Rig::new();
    rig.ran("one", 5);
    let january = month("2026-01");
    rig.pass(20 * 24);
    rig.asked(january, How::IfOld).await.expect("asked");
    rig.pass(-20 * 24);
    let now = rig.fake.now();
    for how in [How::Again, How::IfOld, How::IfOld] {
        rig.asked(january, how).await.expect("asked");
        assert_eq!(rig.compared(january).read_at, Some(now));
    }
    assert_eq!(rig.fake.bill_questions(), 2);
}

fn line(tag: &RecordId, part: &str, micros: u64) -> KeptLine {
    KeptLine {
        day: "2026-01-01".parse().expect("a day"),
        kind: "use".to_owned(),
        part: part.to_owned(),
        tag: Some(tag.clone()),
        thing: None,
        what: "by hand".to_owned(),
        amount: Usd::from_micros(micros),
    }
}

/// The disk is billed from the start on. That it cost more than expected on the day of the end does not say that it
/// stayed, because the server may have.
#[test]
fn a_surplus_on_the_day_of_the_end_is_not_called_a_disk() {
    let rig = Rig::new();
    let id = rig.ran("one", 2);
    let lines = vec![line(&id, "server", 1_000_000), line(&id, "disk", 3_000_000)];
    rig.told("2026-01", Some(rig.fake.now()), lines);
    let one = rig.compared(month("2026-01"));
    adds_up(&one);
    assert_eq!(gap(&one, Name::Storage), 0);
    let counted = 2 * i128::from(PRICE.micros());
    assert_eq!(gap(&one, Name::NotExplained), 4_000_000 - counted);
}

#[tokio::test]
async fn a_disk_that_stayed_is_storage_from_the_day_after() {
    let rig = Rig::new();
    rig.fake.let_disks_stay();
    rig.ran("one", 5);
    rig.pass(72);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    adds_up(&one);
    let an_hour = i128::from(DISK_PRICE.micros());
    // The first day has 19 hours after the end, and nobody can tell them from the time before it.
    assert_eq!(gap(&one, Name::Storage), (72 - 19) * an_hour);
    assert_eq!(gap(&one, Name::NotExplained), 19 * an_hour);
}

#[tokio::test]
async fn a_server_that_ran_on_is_not_called_a_disk_that_stayed() {
    let rig = Rig::new();
    rig.fake.let_disks_stay();
    rig.ran_on("one", 2, 30);
    rig.pass(48);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    adds_up(&one);
    assert_eq!(gap(&one, Name::Storage), 0);
    let more = 30 * PRICE.micros() + 48 * DISK_PRICE.micros();
    assert_eq!(gap(&one, Name::NotExplained), i128::from(more));
}

#[test]
fn a_bill_that_does_not_say_until_when_it_counted_claims_no_lower_price() {
    let rig = Rig::new();
    let id = rig.ran("one", 48);
    let half = 24 * PRICE.micros();
    let gaps = |until: Option<Timestamp>| {
        rig.told("2026-01", until, vec![line(&id, "server", half)]);
        let one = rig.compared(month("2026-01"));
        adds_up(&one);
        (gap(&one, Name::PerhapsNotYet), gap(&one, Name::OtherPrice))
    };
    assert_eq!(gaps(None), (-i128::from(half), 0));
    assert_eq!(gaps(Some(rig.fake.now())), (0, -i128::from(half)));
}

#[tokio::test]
async fn a_server_whose_record_is_lost_is_still_ours() {
    let mut rig = Rig::new();
    let known = rig.ran("one", 5);
    let ghost = random::record_id(rig.fake.now()).expect("an ID");
    rig.fake.start_elsewhere("ghost", &ghost);
    rig.pass(3);
    rig.lost.push(ghost);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    adds_up(&one);
    assert!(one.at_least);
    assert_eq!(one.not_ours, Some(Usd::ZERO));
    let its = 3 * PRICE.micros() + TRAFFIC.micros();
    assert_eq!(gap(&one, Name::Unread), i128::from(its));
    let ids: Vec<_> = one.servers.iter().map(|its| &its.id).collect();
    assert_eq!(ids, [&known]);
}

#[test]
fn a_server_whose_cost_nobody_knows_stands_first_and_not_at_zero() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.asked_for("no answer");
    rig.pass(1);
    let (from, to) = month("2026-01").edges(&TimeZone::UTC).expect("a month");
    let ask = Ask {
        from,
        to,
        by: By::Server,
        sort: Sort::Cost,
        top: None,
        project: None,
        account: None,
    };
    rig.at_desk(|desk, book| {
        let report = Report::make(desk, book, &ask).expect("a report");
        let rows = report.rows.iter();
        let rows: Vec<_> = rows.map(|row| (row.name.as_str(), row.at_least)).collect();
        assert_eq!(rows, [("no answer", true), ("one", false)]);
        assert!(report.at_least && report.total.at_least);
        let records = desk.store.list(false).expect("read");
        let what = (Rows::Groups, Format::Csv);
        let file = export(desk, &records, book, &ask, what).expect("a file");
        let line = file.lines().find(|line| line.starts_with("no answer"));
        // Nothing stands where nobody knows it.
        assert!(line.expect("a line").contains(",0,,true,"), "{file}");
    });
}

#[tokio::test]
async fn an_account_that_shows_no_bill_says_so() {
    let rig = Rig::new();
    rig.fake.make_trouble(Operation::Bill, Trouble::NotAllowed);
    let why = rig.asked(month("2026-01"), How::IfOld).await;
    assert_ne!(why.expect_err("refused").cause, Cause::Internal);
}

/// However a month is grouped, it is the same money.
#[test]
fn every_grouping_has_the_same_total() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.ran("two", 30);
    let (from, to) = month("2026-01").edges(&TimeZone::UTC).expect("a month");
    let by = [
        "project",
        "account",
        "server",
        "type",
        "day",
        "month",
        "label:team",
    ];
    for by in by {
        let ask = Ask {
            from,
            to,
            by: by.parse::<By>().expect(by),
            sort: Sort::Cost,
            top: None,
            project: None,
            account: None,
        };
        let report = rig.at_desk(|desk, book| Report::make(desk, book, &ask).expect(by));
        let sum: u64 = report.rows.iter().map(|row| row.cost.micros()).sum();
        assert_eq!(sum, 35 * anyrig_fake::PRICE.micros(), "{by}");
        assert_eq!(report.total.cost.micros(), sum, "{by}");
    }
}
