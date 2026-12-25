use super::*;

fn now() -> Timestamp {
    "2026-01-01T00:00:00Z".parse().expect("a time")
}

fn one(server_type: Option<&str>, count: Option<u32>, used: Option<u32>) -> Reservation {
    Reservation {
        id: "r-1".to_owned(),
        kind: "capacity reservation".to_owned(),
        region: Some("here-1".to_owned()),
        server_type: server_type.map(str::to_owned),
        count,
        used,
        ends: None,
        price_per_hour: None,
    }
}

fn covered(told: &[Reservation], started: u32) -> Covered {
    covers(told, "big", "here-1", started, now()).0
}

#[test]
fn only_a_free_place_for_this_very_type_is_certain() {
    assert_eq!(covered(&[], 0), Covered::No);
    assert_eq!(
        covered(&[one(Some("big"), Some(2), Some(1))], 0),
        Covered::Yes
    );
    assert_eq!(
        covered(&[one(Some("big"), Some(2), Some(2))], 0),
        Covered::No
    );
    assert_eq!(
        covered(&[one(Some("small"), Some(2), Some(0))], 0),
        Covered::No
    );
    // Nobody can tell whether another server uses it.
    assert_eq!(
        covered(&[one(Some("big"), Some(2), None)], 0),
        Covered::Maybe
    );
    assert_eq!(covered(&[one(None, None, None)], 0), Covered::Maybe);
    // It is for several types, and nobody says whether this is one of them.
    assert_eq!(covered(&[one(None, Some(10), Some(3))], 0), Covered::Maybe);
    assert_eq!(covered(&[one(None, Some(3), Some(3))], 0), Covered::No);
    // What this computer started since the provider was asked may stand on the free place.
    assert_eq!(
        covered(&[one(Some("big"), Some(2), Some(1))], 1),
        Covered::No
    );
}

#[test]
fn one_that_is_over_or_elsewhere_covers_nothing() {
    let free = one(Some("big"), Some(1), Some(0));
    let over = Reservation {
        ends: Some(now()),
        ..free.clone()
    };
    let elsewhere = Reservation {
        region: Some("there-2".to_owned()),
        ..free.clone()
    };
    let everywhere = Reservation {
        region: None,
        ..free
    };
    assert_eq!(covered(&[over, elsewhere], 0), Covered::No);
    assert_eq!(covered(&[everywhere], 0), Covered::Yes);
}

#[test]
fn only_machines_that_bill_unused_are_wasted() {
    let times = Times {
        zone: jiff::tz::TimeZone::UTC,
        twelve_hours: false,
    };
    let shown = |one: Reservation| Reserved::of("work", "aws", one, now(), &times);
    assert!(shown(one(Some("big"), Some(2), Some(1))).is_wasted);
    assert!(!shown(one(Some("big"), Some(2), Some(2))).is_wasted);
    // Its use is not known, which is not the same as unused.
    let unknown = shown(one(Some("big"), Some(2), None));
    assert_eq!((unknown.is_wasted, unknown.free), (false, None));
    assert_eq!(unknown.price, "not known");
    let discount = Reservation {
        kind: "savings plan".to_owned(),
        ..one(None, Some(1), Some(0))
    };
    assert!(!shown(discount).is_wasted);
}
