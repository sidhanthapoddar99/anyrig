//! How long servers did nothing, as a report adds it up. What was seen of each hour is given by hand here, and an
//! hour of a server costs $0.36.

use anyrig_fake::PRICE;
use anyrig_money::{Ask, By, Format, HoursSeen, Report, ReportRow, Rows, Sort, export};
use anyrig_types::{look::HourUse, money::Usd};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::rig::Rig;

const HOUR: SignedDuration = SignedDuration::from_hours(1);
const MINUTE: u32 = 60;

/// From the first moment of the fake's clock on: how many minutes somebody saw of each hour, and in how many of them
/// the server did nothing. An hour of which nobody saw anything is not in the list.
fn seen(from: Timestamp, hours: &[Option<(u32, u32)>]) -> Vec<HourUse> {
    let hours = (0..).zip(hours).filter_map(|(at, one)| {
        let (seen, idle) = (*one)?;
        Some(HourUse {
            hour: from + HOUR * at,
            seconds_seen: seen * MINUTE,
            idle_seconds: idle * MINUTE,
            cpu: None,
            memory: None,
            gpu_seconds: 0,
            gpu: None,
            net: None,
        })
    });
    hours.collect()
}

const IDLE: Option<(u32, u32)> = Some((60, 60));
const AWAKE: Option<(u32, u32)> = Some((60, 0));
const NOBODY: Option<(u32, u32)> = None;

fn ask(from: Timestamp, to: Timestamp, sort: Sort) -> Ask {
    Ask {
        from,
        to,
        by: By::Server,
        sort,
        top: None,
        project: None,
        account: None,
    }
}

fn report(rig: &Rig, ask: &Ask, seen: &HoursSeen) -> Report {
    rig.at_desk(|desk, book| Report::make(desk, book, ask, seen).expect("a report"))
}

/// The seconds, and whether they are the least it can be.
fn idle(row: &ReportRow) -> Option<(u64, bool)> {
    row.idle.as_ref().map(|its| (its.seconds, its.at_least))
}

fn names(report: &Report) -> Vec<&str> {
    report.rows.iter().map(|row| row.name.as_str()).collect()
}

#[test]
fn an_hour_that_nobody_saw_is_neither_idle_nor_busy() {
    let rig = Rig::new();
    let from = rig.now();
    let id = rig.ran("one", 5);
    let ask = ask(from, from + HOUR * 24, Sort::Cost);
    let of = |hours: &[Option<(u32, u32)>]| {
        let seen = HoursSeen::from([(id.clone(), seen(from, hours))]);
        report(&rig, &ask, &seen).total
    };
    let row = of(&[IDLE, Some((60, 30)), NOBODY, AWAKE, IDLE]);
    assert_eq!(idle(&row), Some((9000, true)));
    let its = row.idle.expect("known");
    assert_eq!(its.cost, Some(Usd::from_micros(900_000)));
    assert_eq!(its.time_words, "at least 2h 30m");
    assert_eq!(its.cost_words, "at least $0.90");
    // It is a part of the cost, and changes nothing about it.
    assert_eq!(
        (row.cost, row.at_least),
        (Usd::from_micros(1_800_000), false)
    );

    let all = of(&[IDLE, AWAKE, IDLE, AWAKE, IDLE]);
    assert_eq!(all.idle.as_ref().expect("known").time_words, "3h 00m");
    assert_eq!(idle(&all), Some((3 * 3600, false)));
    assert_eq!(idle(&of(&[AWAKE; 5])), Some((0, false)));
    // Somebody saw only work, so nobody can say that it was never idle.
    assert_eq!(idle(&of(&[AWAKE, AWAKE, NOBODY, AWAKE, AWAKE])), None);
    assert_eq!(idle(&of(&[NOBODY; 5])), None);
    // Half an hour of an hour was seen.
    assert_eq!(
        idle(&of(&[Some((30, 30)), IDLE, IDLE, IDLE, IDLE])),
        Some((4 * 3600 + 1800, true))
    );
}

#[test]
fn a_server_that_nobody_saw_makes_the_sum_the_least() {
    let rig = Rig::new();
    let from = rig.now();
    let id = rig.ran("one", 2);
    rig.ran("two", 2);
    let ask = ask(from, from + HOUR * 24, Sort::Idle);
    let seen = HoursSeen::from([(id, seen(from, &[IDLE, IDLE]))]);
    let its = report(&rig, &ask, &seen);
    assert_eq!(names(&its), ["one", "two"], "the unknown one is last");
    assert_eq!(idle(&its.rows[0]), Some((7200, false)));
    assert_eq!(idle(&its.rows[1]), None);
    assert_eq!(idle(&its.total), Some((7200, true)));
}

#[test]
fn a_server_whose_cost_nobody_knows_ran_for_a_time_that_nobody_knows_either() {
    let rig = Rig::new();
    let from = rig.now();
    let id = rig.ran("one", 2);
    let ask = ask(from, from + HOUR * 24, Sort::Idle);
    let seen = HoursSeen::from([(id, seen(from, &[IDLE, IDLE]))]);
    assert_eq!(idle(&report(&rig, &ask, &seen).total), Some((7200, false)));
    rig.asked_for("no answer");
    rig.pass(1);
    assert_eq!(idle(&report(&rig, &ask, &seen).total), Some((7200, true)));
}

/// Days begin at half an hour in some countries, and an hour that was written down is one sum.
#[test]
fn an_hour_that_an_edge_cuts_gives_each_side_only_what_is_sure() {
    let rig = Rig::new();
    let from = rig.now();
    let id = rig.ran("one", 1);
    let half = from + SignedDuration::from_mins(30);
    let sides = |minutes| {
        let seen = HoursSeen::from([(id.clone(), seen(from, &[Some((60, minutes))]))]);
        [(from, half), (half, from + HOUR)].map(|(from, to)| {
            let its = report(&rig, &ask(from, to, Sort::Cost), &seen);
            idle(&its.total)
        })
    };
    assert_eq!(sides(60), [Some((1800, false)); 2]);
    assert_eq!(sides(0), [Some((0, false)); 2]);
    // 45 idle minutes do not fit into one half, so 15 of them were in each.
    assert_eq!(sides(45), [Some((900, true)); 2]);
    // Half an hour can lie in either.
    assert_eq!(sides(30), [None; 2]);
}

/// The question that a report answers: which server was the most idle, and which one cost the most by it.
#[test]
fn the_most_idle_one_and_the_dearest_idle_one_come_first() {
    let rig = Rig::new();
    let from = rig.now();
    let cheap = rig.ran("cheap", 3);
    let dear = rig.ran_at("dear", 3, Usd::from_micros(10 * PRICE.micros()));
    rig.ran("dark", 3);
    let hours = |quiet: usize, at: i64| {
        let mut all = vec![NOBODY; usize::try_from(at).expect("small")];
        all.extend((0..3).map(|hour| if hour < quiet { IDLE } else { AWAKE }));
        seen(from, &all)
    };
    let seen = HoursSeen::from([(cheap, hours(3, 0)), (dear, hours(1, 3))]);
    let by = |sort: &str| {
        let sort = sort.parse().expect("an order");
        report(&rig, &ask(from, from + HOUR * 24, sort), &seen)
    };
    assert_eq!(names(&by("idle")), ["cheap", "dear", "dark"]);
    assert_eq!(names(&by("idle-cost")), ["dear", "cheap", "dark"]);
    assert_eq!(names(&by("name")), ["cheap", "dark", "dear"]);
    assert!("lazy".parse::<Sort>().is_err());
}

/// Nobody saves dollars at a server that is paid in units.
#[test]
fn a_server_that_is_paid_in_units_shows_no_idle_dollars() {
    let rig = Rig::new();
    let from = rig.now();
    let paid = rig.pays_in_units("paid", Some(2)).expect("it ran");
    let ask = ask(from, from + HOUR * 24, Sort::IdleCost);
    let mut all = HoursSeen::from([(paid, seen(from, &[IDLE, IDLE]))]);
    let its = report(&rig, &ask, &all).total.idle.expect("known");
    assert_eq!(its.cost, None);
    assert_eq!(its.units[0].amount.as_deref(), Some("7.2"));
    assert_eq!(its.cost_words, "7.2 compute units");

    let dollars = rig.ran("dollars", 1);
    all.insert(dollars, seen(from, &[NOBODY, NOBODY, IDLE]));
    let its = report(&rig, &ask, &all);
    assert_eq!(names(&its), ["paid", "dollars"]);
    let its = its.total.idle.expect("known");
    assert_eq!(its.cost, Some(PRICE), "only what is paid in dollars");
    assert_eq!(its.cost_words, "$0.36 and 7.2 compute units");
}

#[test]
fn a_file_holds_the_idle_time_of_each_server_and_each_day() {
    let rig = Rig::new();
    let from = rig.now();
    let one = rig.ran("one", 2);
    rig.ran("two", 2);
    let seen = HoursSeen::from([(one, seen(from, &[IDLE, AWAKE]))]);
    let ask = ask(from, from + HOUR * 24, Sort::Cost);
    let file = |rows| {
        rig.at_desk(|desk, book| {
            let records = desk.store.list(false).expect("read");
            export(desk, &records, book, &ask, &seen, (rows, Format::Csv)).expect("a file")
        })
    };
    let servers = file(Rows::Servers);
    let line = |name: &str| {
        let part = format!(",{name},");
        let line = servers.lines().find(|line| line.contains(&part));
        line.expect("a line").to_owned()
    };
    assert!(line("one").ends_with(",7200,0.720000,3600,false,0.360000,,0,0.000000,USD"));
    assert!(line("two").ends_with(",7200,0.720000,,true,,,0,0.000000,USD"));
    let days = file(Rows::Days);
    let day = days.lines().nth(1).expect("a day");
    assert_eq!(
        day,
        "2026-01-01,2,0,14400,1.440000,false,0.000000,3600,true,0.360000,,0,0.000000,USD"
    );
    assert_eq!(from.to_zoned_datetime(TimeZone::UTC).hour(), 0);
}
