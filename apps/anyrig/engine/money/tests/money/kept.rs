//! What is kept without a server, in the same reports and beside the same bill as the servers.

use anyrig_base::random;
use anyrig_fake::{KEPT_PRICE, Operation, PRICE, Trouble};
use anyrig_money::{Ask, By, HoursSeen, Name, Report, Sort, State, fetch::How};
use anyrig_store::money::KeptLine;
use anyrig_types::money::Usd;
use jiff::{SignedDuration, tz::TimeZone};

use crate::{
    bills::{adds_up, gap, month, signed},
    rig::Rig,
};

/// Nobody saw anything of any server.
const NOBODY: HoursSeen = HoursSeen::new();

/// What so many GiB count as for so many hours.
fn cost_of(gib: u64, hours: i64) -> Usd {
    let time = SignedDuration::from_hours(hours);
    anyrig_caps::cost_of_keeping(KEPT_PRICE, gib << 30, time).expect("a small sum")
}

/// The provider bills by the real month, and the count goes by the shortest one, so it is never less.
#[tokio::test]
async fn what_is_kept_is_counted_and_finds_its_own_lines() {
    let rig = Rig::new();
    let server = rig.ran("one", 5);
    let bucket = rig.keeps("files", 100).await;
    let snapshot = rig.keeps_a_snapshot("setup", 10);
    rig.pass(100);
    let january = month("2026-01");
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    adds_up(&one);
    let kept = cost_of(100, 100).micros() + cost_of(10, 100).micros();
    assert_eq!(one.counted.micros(), 5 * PRICE.micros() + kept);
    let kinds = one.things.iter().map(|its| (its.kind.as_str(), &its.id));
    let mut kinds: Vec<_> = kinds.collect();
    assert_eq!(kinds[0], ("server", &server));
    // Both came in the same moment, so either can stand first.
    kinds.sort_unstable();
    assert_eq!(kinds[..1], [("bucket", &bucket)]);
    assert_eq!(kinds[2..], [("snapshot", &snapshot)]);
    for its in &one.things {
        assert!(
            its.billed.is_some_and(|billed| billed > Usd::ZERO),
            "{its:?}"
        );
    }
    let less = gap(&one, Name::KeptForLess);
    assert!(less < 0 && less > -i128::from(kept / 5), "{:?}", one.gaps);
    assert_eq!(gap(&one, Name::NotExplained), 0, "{:?}", one.gaps);
    assert_eq!(
        (one.not_ours, one.not_told),
        (Some(Usd::ZERO), Some(Usd::ZERO))
    );
}

/// The tag of what is kept has to be switched on by itself. Until then its lines are without a name, and they are
/// neither a server's nor called somebody else's.
#[tokio::test]
async fn a_line_that_names_nothing_is_not_explained_and_on_no_server() {
    let rig = Rig::new();
    rig.ran("one", 5);
    rig.keeps("files", 100).await;
    rig.pass(100);
    let january = month("2026-01");
    rig.fake.make_trouble(Operation::Bill, Trouble::KeptTagOff);
    rig.asked(january, How::IfOld).await.expect("asked");
    let one = rig.compared(january);
    adds_up(&one);
    assert_eq!(one.state, State::NotFinal);
    assert!(one.not_told.is_some_and(|its| its > Usd::ZERO));
    assert_eq!(one.not_ours, Some(Usd::ZERO));
    assert_eq!(one.things[1].billed, None);
    let counted = i128::from(cost_of(100, 100).micros());
    assert_eq!(gap(&one, Name::KeptWithoutLine), -counted);
    assert_eq!(gap(&one, Name::NotExplained), 0, "{:?}", one.gaps);
    assert!(one.fix.is_some_and(|fix| fix.contains("what is kept")));
}

/// Somebody made it in the console from the disk of a server, and the server's tag went with it.
#[test]
fn a_snapshot_with_the_tag_of_a_server_is_not_pushed_onto_that_server() {
    let rig = Rig::new();
    let id = rig.ran("one", 5);
    let line = |part: &str, micros| KeptLine {
        day: "2026-01-01".parse().expect("a day"),
        kind: "use".to_owned(),
        part: part.to_owned(),
        tag: Some(id.clone()),
        thing: None,
        what: "by hand".to_owned(),
        amount: Usd::from_micros(micros),
    };
    let lines = vec![
        line("server", 5 * PRICE.micros()),
        line("snapshot", 700_000),
    ];
    rig.told("2026-01", Some(rig.now()), lines);
    let one = rig.compared(month("2026-01"));
    adds_up(&one);
    assert_eq!(
        one.things[0].billed,
        Some(Usd::from_micros(5 * PRICE.micros()))
    );
    assert_eq!(gap(&one, Name::NotExplained), 700_000);
    assert_eq!(one.not_ours, Some(Usd::ZERO));
}

#[tokio::test]
async fn a_kept_thing_whose_record_is_lost_is_still_ours() {
    let mut rig = Rig::new();
    rig.ran("one", 5);
    let ghost = random::record_id(rig.now()).expect("an ID");
    let its = rig.fake.start_elsewhere("ghost", &ghost);
    rig.fake.end_in_console(&its);
    rig.pass(1);
    rig.lost.push(ghost.clone());
    let line = KeptLine {
        day: "2026-01-01".parse().expect("a day"),
        kind: "use".to_owned(),
        part: "snapshot".to_owned(),
        tag: Some(ghost),
        thing: None,
        what: "by hand".to_owned(),
        amount: Usd::from_micros(300_000),
    };
    rig.told("2026-01", Some(rig.now()), vec![line]);
    let one = rig.compared(month("2026-01"));
    adds_up(&one);
    assert_eq!(gap(&one, Name::Unread), 300_000);
    assert_eq!(
        (one.not_ours, one.not_told),
        (Some(Usd::ZERO), Some(Usd::ZERO))
    );
    assert_eq!(signed(one.billed.expect("a bill")), 300_000);
}

/// However a month is grouped, it is the same money.
#[tokio::test]
async fn every_grouping_has_the_same_total() {
    let rig = Rig::new();
    rig.keeps("files", 100).await;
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
        let report = rig.at_desk(|desk, book| Report::make(desk, book, &ask, &NOBODY).expect(by));
        let sum: u64 = report.rows.iter().map(|row| row.cost.micros()).sum();
        let kept: u64 = report.rows.iter().map(|row| row.kept_cost.micros()).sum();
        assert_eq!(kept, cost_of(100, 35).micros(), "{by}");
        assert_eq!(sum, 35 * PRICE.micros() + kept, "{by}");
        assert_eq!(report.total.cost.micros(), sum, "{by}");
        assert_eq!((report.total.servers, report.total.kept), (2, 1), "{by}");
    }
}
