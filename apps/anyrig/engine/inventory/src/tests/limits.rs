use super::*;
use crate::view::{Limit, Span};

fn row<'a>(snapshot: &'a Snapshot, account: Option<&str>, span: Span) -> &'a Limit {
    snapshot
        .limits
        .iter()
        .find(|one| one.account.as_deref() == account && one.span == span)
        .expect("a row for each cap that can be set")
}

#[test]
fn a_day_of_a_cap_is_the_last_24_hours_and_not_since_midnight() {
    let rig = Rig::new(CONFIG);
    // Two dollars, all of them before midnight and within the last 24 hours.
    rig.server(
        "evening",
        "2026-12-01T16:00:00Z",
        "2026-12-01T20:00:00Z",
        Some(("2026-12-01T17:00:00Z", "2")),
    );
    // Four dollars. Half of the time is more than 24 hours ago.
    rig.server(
        "yesterday",
        "2026-11-30T18:00:00Z",
        "2026-11-30T22:00:00Z",
        Some(("2026-11-30T20:00:00Z", "4")),
    );
    let snapshot = rig.read();
    assert_eq!(snapshot.spending.today, Usd::ZERO);
    let day = row(&snapshot, None, Span::Day);
    assert_eq!((day.used, day.left), (usd("4"), Some(usd("1"))));
}

#[test]
fn what_is_set_aside_is_taken_from_what_is_left() {
    let rig = Rig::new(CONFIG);
    // One hour of four has run: two dollars spent, and six still set aside.
    rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let snapshot = rig.read();
    let day = row(&snapshot, None, Span::Day);
    assert_eq!((day.used, day.reserved), (usd("2"), usd("6")));
    assert_eq!(
        day.left,
        Some(Usd::ZERO),
        "eight are taken of a cap of five"
    );
    let month = row(&snapshot, None, Span::Month);
    assert_eq!((month.cap, month.left), (None, None));
    let account = row(&snapshot, Some("main"), Span::Month);
    assert_eq!(account.left, Some(usd("42")));
    assert_eq!(row(&snapshot, Some("main"), Span::Day).cap, None);
}

#[test]
fn an_account_counts_only_its_own_servers() {
    let rig = Rig::new(&CONFIG.replace("profile = \"work\"", "profile = \"other\""));
    rig.server(
        "build",
        "2026-12-01T18:00:00Z",
        "2026-12-01T22:00:00Z",
        None,
    );
    let snapshot = rig.read();
    let account = row(&snapshot, Some("main"), Span::Month);
    assert_eq!((account.used, account.reserved), (Usd::ZERO, Usd::ZERO));
    assert_eq!(row(&snapshot, None, Span::Month).used, usd("2"));
}

#[test]
fn nothing_is_left_to_tell_when_a_cost_is_not_known() {
    let rig = Rig::new(CONFIG);
    rig.server_in(ServerState::Ending, None, "2026-12-01T18:55:00Z");
    let snapshot = rig.read();
    let day = row(&snapshot, None, Span::Day);
    assert_eq!((day.at_least, day.left), (true, None));
    assert_eq!(day.reserved, usd("8"), "all of it stays set aside");
}
