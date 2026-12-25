use anyrig_types::specs::Specs;

use super::*;

fn specs(cpus: Option<u32>) -> Specs {
    Specs {
        cpus,
        ..Specs::default()
    }
}

fn quota(most: u64, used: Option<u64>) -> Quota {
    Quota {
        name: "Running servers".to_owned(),
        region: "here-1".to_owned(),
        capacity: Some(Capacity::OnDemand),
        server_types: vec!["big".to_owned(), "small".to_owned()],
        measure: "vCPUs".to_owned(),
        most,
        used,
        more: None,
    }
}

const PAID: Capacity = Capacity::OnDemand;

fn fits(quotas: &[Quota], cpus: Option<u32>, count: u64) -> Option<Result<u64, u64>> {
    match room_for(quotas, ("big", &specs(cpus), PAID), count, &[]) {
        Room::For(more) => Some(Ok(more)),
        Room::Full { fits, .. } => Some(Err(fits)),
        Room::NotKnown => None,
    }
}

#[test]
fn a_quota_counts_in_its_own_measure() {
    assert_eq!(fits(&[quota(32, Some(0))], Some(8), 1), Some(Ok(4)));
    assert_eq!(fits(&[quota(32, Some(24))], Some(8), 1), Some(Ok(1)));
    assert_eq!(fits(&[quota(32, Some(25))], Some(8), 1), Some(Err(0)));
    // Room for some of them is not room for all.
    assert_eq!(fits(&[quota(32, Some(16))], Some(8), 3), Some(Err(2)));
    // It was lowered under what runs already.
    assert_eq!(fits(&[quota(8, Some(32))], Some(8), 1), Some(Err(0)));
    let servers = Quota {
        measure: "servers".to_owned(),
        ..quota(2, Some(1))
    };
    assert_eq!(fits(std::slice::from_ref(&servers), None, 1), Some(Ok(1)));
    // The smallest of several quotas is the one that counts.
    assert_eq!(
        fits(&[quota(64, Some(0)), servers], Some(8), 2),
        Some(Err(1))
    );
}

#[test]
fn what_nobody_knows_neither_refuses_nor_says_that_there_is_room() {
    assert_eq!(fits(&[], Some(8), 1), None);
    assert_eq!(fits(&[quota(32, None)], Some(8), 1), None);
    assert_eq!(fits(&[quota(32, Some(32))], None, 1), None);
    let odd = Quota {
        measure: "normalized units".to_owned(),
        ..quota(1, Some(1))
    };
    assert_eq!(fits(&[odd], Some(8), 1), None);
    let others = Quota {
        server_types: Vec::new(),
        ..quota(0, Some(0))
    };
    assert_eq!(fits(&[others], Some(8), 1), None);
    // One with room says nothing about the other. One without room is enough.
    assert_eq!(
        fits(&[quota(32, Some(0)), quota(32, None)], Some(8), 1),
        None
    );
    let both = [quota(32, None), quota(32, Some(32))];
    assert_eq!(fits(&both, Some(8), 1), Some(Err(0)));
}

#[test]
fn servers_that_the_provider_did_not_count_yet_take_their_room() {
    let quotas = [quota(32, Some(8))];
    let running = |cpus, how| vec![("small".to_owned(), specs(cpus), how); 2];
    let room = |running: &[_]| room_for(&quotas, ("big", &specs(Some(8)), PAID), 1, running);
    assert_eq!(room(&running(Some(8), PAID)), Room::For(1));
    assert_eq!(room(&running(Some(8), Capacity::Spot)), Room::For(3));
    assert!(matches!(
        room(&running(Some(12), PAID)),
        Room::Full { used: 32, .. }
    ));
}

#[test]
fn an_account_is_close_from_four_fifths_on() {
    let of = |most, used| Limit::of("work", "aws", quota(most, used));
    for (most, used, percent, is_close) in [
        (100, Some(79), Some(79), false),
        (100, Some(80), Some(80), true),
        (8, Some(32), Some(400), true),
        (100, None, None, false),
        // Nothing is allowed and nothing runs, so nobody has to do anything about it.
        (0, Some(0), Some(100), false),
    ] {
        let one = of(most, used);
        assert_eq!((one.percent, one.is_close), (percent, is_close), "{one:?}");
    }
    assert_eq!(of(100, None).used_says, "not known");
}
