//! Servers that the provider may take back: what they count, which one starts, and how their end reads.

use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Outcome, Request, Stop};
use anyrig_types::{
    cause::Cause,
    money::Usd,
    server::{Capacity, EndedHow},
};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

fn spot() -> Request {
    Request {
        capacity: Capacity::Spot,
        ..request()
    }
}

/// The price of a spot server can rise up to the one on demand, so a cap holds for that one.
#[tokio::test]
async fn a_spot_server_sets_aside_what_one_on_demand_costs() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    let on_demand = rig.life().quote(&request()).await.unwrap();
    let started = rig.life().start(&spot()).await.unwrap();
    assert_eq!(started.most, on_demand.most);
    let server = started.record.server().unwrap();
    assert!(server.hour_so_far() < server.price_per_hour);
    let most = server
        .price_per_hour
        .per_hour_for(SignedDuration::from_hours(HOURS));
    assert_eq!(started.most, most);
}

#[tokio::test]
async fn without_spot_one_server_on_demand_starts_and_says_why() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    rig.fake.run_out_of_spot(false);
    let any = rig
        .life()
        .start_any(&spot(), &Stop::default())
        .await
        .unwrap();
    let server = any.started.record.server().unwrap();
    assert_eq!(server.capacity, Capacity::OnDemand);
    assert_eq!(any.fell_back.unwrap().0.cause, Cause::NoCapacity);
    assert_eq!(rig.fake.left().len(), 1);
}

/// A lost answer may hide a server that runs, so nobody starts a dearer one beside it.
#[tokio::test]
async fn a_lost_answer_never_leads_to_a_second_server() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    let late = Trouble::ShowsUpLate { minutes: 600 };
    rig.fake.make_trouble(Operation::Start, late);
    let refused = rig.life().start_any(&spot(), &Stop::default()).await;
    assert!(refused.is_err());
    assert_eq!(rig.fake.starts(), 1);
}

#[tokio::test]
async fn a_server_that_was_taken_back_closes_with_that_reason_and_its_own_price() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    let started = rig.life().start(&spot()).await.unwrap();
    let id = started.record.id.clone();
    rig.fake.take_back(
        started
            .record
            .server()
            .unwrap()
            .provider_id
            .as_deref()
            .unwrap(),
    );
    let outcome = rig.life().recover_one(&id).await.unwrap();
    assert_eq!(outcome, Outcome::TakenBack);
    let records = rig.records();
    let record = records.iter().find(|one| one.id == id).unwrap();
    assert!(!record.is_open());
    let server = record.server().unwrap();
    assert_eq!(server.taking.ended_how, Some(EndedHow::TakenBack));
    assert!(server.hour_so_far() > Usd::ZERO);
}
