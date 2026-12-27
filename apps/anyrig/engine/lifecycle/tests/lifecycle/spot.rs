//! Servers that the provider may take back: what they count, which one starts, and how their end reads.

use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::{Both, Outcome, Request, Stop};
use anyrig_types::{
    cause::Cause,
    id::RecordId,
    money::Usd,
    server::{Capacity, EndedHow},
};
use jiff::SignedDuration;

use crate::{
    caps::{hours, refused},
    rig::{HOURS, Rig, request},
};

const ANSWER: std::time::Duration = std::time::Duration::from_secs(10);

fn spot() -> Request {
    Request {
        capacity: Capacity::Spot,
        ..request()
    }
}

async fn ends(rig: &Rig, id: &RecordId) {
    rig.life().end(id).await.unwrap();
    assert_eq!(
        rig.server(id).taking.ended_how,
        Some(EndedHow::ByYou),
        "it ran until then"
    );
    rig.assert_settled();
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
    ends(&rig, &started.record.id).await;
}

#[tokio::test]
async fn without_spot_one_server_on_demand_starts_and_says_why() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    rig.fake.run_out_of_spot(false);
    let any = rig
        .life()
        .start_any(&Both::of(&spot()), None, &Stop::default())
        .await
        .unwrap();
    let server = any.started.servers[0].server().unwrap();
    assert_eq!(server.capacity, Capacity::OnDemand);
    assert_eq!(any.fell_back.unwrap().cause, Cause::NoCapacity);
    assert_eq!(rig.fake.left().len(), 1);
    ends(&rig, &any.started.servers[0].id).await;
}

/// A lost answer may hide a server that runs, so nobody starts a dearer one beside it.
#[tokio::test]
async fn a_lost_answer_never_leads_to_a_second_server() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    let late = Trouble::ShowsUpLate { minutes: 600 };
    rig.fake.make_trouble(Operation::Start, late);
    let refused = rig
        .life()
        .start_any(&Both::of(&spot()), None, &Stop::default())
        .await;
    assert!(refused.is_err());
    assert_eq!(rig.fake.starts(), 1);
    // Once it shows up, the next look ends it.
    rig.fake.pass_time(SignedDuration::from_mins(601));
    rig.recover().await;
    rig.assert_settled();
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
    let outcome = rig.life().recover_one(&id, ANSWER).await.unwrap();
    assert_eq!(outcome, Outcome::TakenBack);
    let records = rig.records();
    let record = records.iter().find(|one| one.id == id).unwrap();
    assert!(!record.is_open());
    let server = record.server().unwrap();
    assert_eq!(server.taking.ended_how, Some(EndedHow::TakenBack));
    assert!(server.hour_so_far() > Usd::ZERO);
}

/// One on demand that somebody ended in the console is gone too early, and nobody took it back.
#[tokio::test]
async fn each_way_to_be_gone_has_its_own_word() {
    let rig = Rig::new();
    let early = rig.start(&request()).await;
    let there = rig.server(&early).provider_id.unwrap();
    rig.fake.end_in_console(&there);
    assert_eq!(rig.recover().await, [Outcome::WentEarly]);
    assert_eq!(
        rig.server(&early).taking.ended_how,
        Some(EndedHow::WentEarly)
    );

    let whole = rig.start(&request()).await;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS));
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    assert_eq!(
        rig.server(&whole).taking.ended_how,
        Some(EndedHow::ByItself)
    );
    rig.assert_settled();
}

/// The provider says it when it is asked, also when the person's own end comes first.
#[tokio::test]
async fn an_end_by_hand_of_one_that_was_taken_back_keeps_the_true_reason() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    let id = rig.start(&spot()).await;
    rig.fake.take_back(&rig.server(&id).provider_id.unwrap());
    rig.life().end(&id).await.unwrap();
    assert_eq!(rig.server(&id).taking.ended_how, Some(EndedHow::TakenBack));
    rig.assert_settled();
}

/// Where a server that is taken back only stands still, its disk bills on and its own end never comes. So somebody has
/// to look, and that is the background service.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn where_a_taken_one_only_stands_still_none_starts_that_nobody_watches() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    rig.fake.be_a_market(anyrig_fake::Market::default());
    let refused = rig.life().start(&spot()).await;
    let refused = refused.expect_err("nobody watches");
    assert_eq!(refused.cause, Cause::Unsupported);
    assert!(refused.fix.contains("anyrig service start"), "{refused:?}");
    assert_eq!(rig.fake.starts(), 0);
    // One on demand is never taken back.
    let id = rig.start(&request()).await;
    ends(&rig, &id).await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_rental_that_was_taken_back_and_stands_still_is_ended_by_the_next_look() {
    let rig = Rig::new();
    rig.fake.rent_spot();
    rig.fake.be_a_market(anyrig_fake::Market::default());
    std::fs::create_dir_all(rig.home.service_lock().parent().unwrap()).unwrap();
    let _service = anyrig_base::lock::Lock::try_take(&rig.home.service_lock())
        .unwrap()
        .unwrap();
    let id = rig.start(&spot()).await;
    assert!(rig.server(&id).taking.stands_still);
    rig.fake.take_back(&rig.server(&id).provider_id.unwrap());
    assert_eq!(rig.fake.left().len(), 1, "it bills on");
    assert_eq!(rig.recover().await, [Outcome::TakenBack]);
    assert_eq!(rig.server(&id).taking.ended_how, Some(EndedHow::TakenBack));
    rig.assert_settled();
}

/// Its own price may have risen while it ran, and nobody tells. So a cap counts it with its price on demand, before and
/// after it is gone, and what it cost by its own price is said beside that.
#[tokio::test]
async fn a_cap_counts_a_spot_server_that_is_gone_with_its_price_on_demand() {
    // Room for five hours on demand, and four of them were used.
    let rig = Rig::with_caps("[caps]\nday = 1.9\n", "");
    rig.fake.rent_spot();
    let id = rig.start(&spot()).await;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS));
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    let server = rig.server(&id);
    assert!(rig.spent() < hours(HOURS.unsigned_abs()));
    assert_eq!(server.price_per_hour, hours(1));
    let two = Request {
        time: SignedDuration::from_hours(2),
        ..request()
    };
    let why = refused(&rig, &two).await;
    assert_eq!(why.cause, Cause::CapReached, "{why:?}");
    let one = Request {
        time: SignedDuration::from_hours(1),
        ..request()
    };
    let last = rig.start(&one).await;
    ends(&rig, &last).await;
}
