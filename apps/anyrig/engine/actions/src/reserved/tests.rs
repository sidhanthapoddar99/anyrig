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
        holds_machines: true,
        gets: Gets::Surely,
    }
}

fn covered(told: &[Reservation], started: u32) -> Covered {
    covers(told, ("big", 1), "here-1", started, now()).covered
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
        holds_machines: false,
        ..one(None, Some(1), Some(0))
    };
    assert!(!shown(discount).is_wasted);
}

/// anyrig names no reservation in a start, so what has to be named is no reason to hope for a cheaper server.
#[test]
fn what_an_ordinary_start_never_gets_covers_nothing_and_is_wasted_all_the_same() {
    let named = Reservation {
        gets: Gets::Never,
        ..one(Some("big"), Some(2), Some(1))
    };
    assert_eq!(covered(std::slice::from_ref(&named), 0), Covered::No);
    let perhaps = Reservation {
        gets: Gets::Perhaps,
        ..named.clone()
    };
    let its = |started| {
        covers(
            std::slice::from_ref(&perhaps),
            ("big", 1),
            "here-1",
            started,
            now(),
        )
    };
    assert_eq!((its(0).covered, its(0).held), (Covered::Maybe, 1));
    // One that this computer started since then may stand on it.
    assert_eq!((its(1).covered, its(1).held), (Covered::No, 0));
    let only_a_price = Reservation {
        gets: Gets::Never,
        ..one(Some("big"), Some(0), None)
    };
    assert_eq!(covered(&[only_a_price], 0), Covered::No);
}

#[test]
fn several_servers_are_covered_only_when_each_has_a_place() {
    let two = [one(Some("big"), Some(3), Some(1))];
    let its = |count| covers(&two, ("big", count), "here-1", 0, now());
    assert_eq!((its(2).covered, its(2).places), (Covered::Yes, 2));
    assert_eq!((its(5).covered, its(5).places), (Covered::Maybe, 2));
    let says = its(5).says(5, None).expect("it is said");
    assert!(says.contains("a free place for 2 of them"), "{says}");
    let says = its(2).says(2, None).expect("it is said");
    assert!(says.starts_with("places for all 2 are free"), "{says}");
}
