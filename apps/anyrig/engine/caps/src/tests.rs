use jiff::{SignedDuration, tz::TimeZone};

use super::*;

fn at(time: &str) -> Timestamp {
    time.parse().expect("a time")
}

fn usd(text: &str) -> Usd {
    Usd::parse(text).expect("an amount")
}

#[test]
fn a_month_begins_at_the_first_moment_of_its_first_day() {
    for (zone, now, begins) in [
        ("UTC", "2026-12-01T00:00:00Z", "2026-12-01T00:00:00Z"),
        // Still the last evening of November there, and then midnight passes.
        (
            "America/New_York",
            "2026-12-01T04:59:59Z",
            "2026-11-01T04:00:00Z",
        ),
        (
            "America/New_York",
            "2026-12-01T05:00:00Z",
            "2026-12-01T05:00:00Z",
        ),
        // The clock goes back at two on the first itself, so this midnight is still an hour earlier.
        (
            "America/New_York",
            "2026-11-01T12:00:00Z",
            "2026-11-01T04:00:00Z",
        ),
        // On this first the clock went from midnight straight to one.
        (
            "America/Asuncion",
            "2017-10-01T04:00:00Z",
            "2017-10-01T04:00:00Z",
        ),
        (
            "America/Asuncion",
            "2017-10-01T03:59:59Z",
            "2017-09-01T04:00:00Z",
        ),
    ] {
        let zone = TimeZone::get(zone).expect("a zone");
        assert_eq!(
            month_start(at(now), &zone),
            Ok(at(begins)),
            "{zone:?} {now}"
        );
    }
}

#[test]
fn a_server_counts_for_an_hour_at_least() {
    let from = at("2026-12-01T00:00:00Z");
    for (minutes, cost) in [(0, "2"), (10, "2"), (60, "2"), (90, "3")] {
        let to = from + SignedDuration::from_mins(minutes);
        assert_eq!(cost_of(usd("2"), from, to), Ok(usd(cost)), "{minutes}");
    }
    let before = from - SignedDuration::from_hours(3);
    assert_eq!(cost_of(usd("2"), from, before), Ok(usd("2")));
    cost_of(Usd::from_micros(u64::MAX), from, from + DAY).expect_err("more than anyrig can count");
}

const DAY: SignedDuration = SignedDuration::from_hours(24);

#[test]
fn a_sum_that_does_not_fit_is_no_small_sum() {
    assert_eq!(sum([usd("1"), usd("2")].into_iter()), Ok(usd("3")));
    sum([Usd::from_micros(u64::MAX), usd("1")].into_iter()).expect_err("too large");
}
