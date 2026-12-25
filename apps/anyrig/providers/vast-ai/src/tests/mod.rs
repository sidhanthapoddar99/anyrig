//! The rules about money, held against a small Vast.ai on this computer.

mod rig;
mod stand_in;

use anyrig_base::{budget, clock::Clock, pace::Pace};
use anyrig_provider_contract::{FailureKind, Order, Provider, WhyGone, Wishes};
use anyrig_types::{money::Usd, server::Capacity};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use rig::{agreed, order, rig, tag, world};
use stand_in::{STARTED, World};

const RENT: &str = "PUT /api/v0/asks/";

#[tokio::test]
async fn a_start_rents_exactly_the_offer_that_was_shown() {
    let rig = rig(world());
    let offers = rig.vast.offers("US").await.expect("offers");
    assert_eq!(offers[0].server_type, order().server_type);
    assert_eq!(offers[0].more.most_servers, Some(1), "it is one machine");
    let machine = rig.vast.start(&order()).await.expect("started");
    assert_eq!(machine.tag, Some(tag()));
    assert!(machine.pending && machine.parts.is_empty());
    assert_eq!(machine.price_per_hour, order().wishes.most_per_hour);
    let world = rig.there.world();
    assert_eq!(world.count(RENT), 1);
    let (_, body) = world
        .asked
        .iter()
        .find(|(asked, _)| asked.starts_with(RENT))
        .expect("asked");
    assert_eq!(body["runtype"], "args");
    assert_eq!(body["args"], json!(["sh", "-c", "the first process"]));
    assert_eq!(body["env"], json!({ "-p 22:22": "1" }));
    // With a price it would be a bid, and that one is only paused at its end.
    assert_eq!(body.get("price"), None);
    assert!(!format!("{machine:?}").contains("s3cret"));
}

#[tokio::test]
async fn nothing_is_rented_without_enough_credit_or_when_nobody_knows_it() {
    for (credit, kind) in [
        (json!(1.05), FailureKind::NotSetUp),
        (json!(-3), FailureKind::NotSetUp),
        // Nobody may think that something was started, so it is no lost answer to a start.
        (Value::Null, FailureKind::Unreachable),
        (json!("10"), FailureKind::Unreachable),
    ] {
        let rig = rig(World { credit, ..world() });
        let failure = rig.vast.start(&order()).await.expect_err("refused");
        assert_eq!(failure.kind, kind, "{failure}");
        assert_eq!(rig.there.world().count(RENT), 0);
    }
    // Another rental uses the same credit up.
    let rig = rig(World {
        credit: json!(1.5),
        ..world()
    });
    rig.there.world().add_rental(5, "somebody else's");
    let failure = rig.vast.start(&order()).await.expect_err("refused");
    assert_eq!(failure.kind, FailureKind::NotSetUp);
}

#[tokio::test]
async fn an_offer_that_changed_since_it_was_shown_is_not_taken() {
    let changes: [(&str, Value); 4] = [
        ("search", json!({ "totalHour": 0.3502 })),
        ("reliability", json!(0.5)),
        ("duration", json!(3.5 * 3600.0)),
        ("gpu_name", json!("GTX 1050")),
    ];
    for (field, value) in changes {
        let rig = rig(world());
        rig.there.world().offers[0][field] = value;
        let failure = rig.vast.start(&order()).await.expect_err("refused");
        assert_eq!(failure.kind, FailureKind::NoCapacity, "{field}: {failure}");
        assert!(!failure.has_run, "{field}");
        assert_eq!(rig.there.world().count(RENT), 0, "{field}");
    }
    let rig = rig(world());
    let nobody_agreed = Order {
        wishes: Wishes::default(),
        ..order()
    };
    rig.vast.start(&nobody_agreed).await.expect_err("refused");
    let spot = Order {
        capacity: Capacity::Spot,
        ..order()
    };
    let failure = rig.vast.start(&spot).await.expect_err("refused");
    assert_eq!(failure.kind, FailureKind::Unsupported);
    assert_eq!(rig.there.world().count(RENT), 0);
}

#[tokio::test]
async fn a_lost_answer_to_a_start_is_said_and_never_asked_again() {
    let rig = rig(World {
        cut: Some(RENT),
        ..world()
    });
    let failure = rig.vast.start(&order()).await.expect_err("lost");
    assert!(failure.may_have_happened(), "{failure}");
    assert_eq!(rig.there.world().count(RENT), 1);
    let found = rig.vast.find(&tag(), "US").await.expect("a list");
    assert_eq!(found.len(), 1);
    assert!(found[0].pending);
}

#[tokio::test]
async fn a_lost_answer_before_the_start_leaves_nothing_behind() {
    for question in [
        "POST /api/v0/bundles/",
        "GET /api/v0/users/",
        "GET /api/v1/instances/",
    ] {
        let rig = rig(World {
            cut: Some(question),
            ..world()
        });
        let failure = rig.vast.start(&order()).await.expect_err("lost");
        assert!(!failure.may_have_happened(), "{question}: {failure}");
        assert_eq!(rig.there.world().count(RENT), 0);
    }
}

#[tokio::test]
async fn a_rental_that_is_not_what_was_asked_for_is_ended_before_the_start_returns() {
    for changed in [
        json!({ "dph_total": 0.7 }),
        json!({ "is_bid": true }),
        json!({ "label": "another" }),
        json!({ "label": null }),
    ] {
        let rig = rig(World {
            changed: changed.clone(),
            ..world()
        });
        let failure = rig.vast.start(&order()).await.expect_err("refused");
        assert_eq!(failure.kind, FailureKind::NoCapacity, "{changed}");
        assert!(failure.has_run, "Vast.ai counted it: {changed}");
        assert!(rig.there.world().rentals.is_empty(), "{changed}");
    }
}

/// Without its label nobody finds it again, so its number may not get lost.
#[tokio::test]
async fn a_wrong_rental_that_does_not_go_is_given_back_with_its_number_and_its_label() {
    for changed in [json!({ "dph_total": 0.7 }), json!({ "label": null })] {
        let rig = rig(World {
            changed: changed.clone(),
            broken: Some("DELETE"),
            ..world()
        });
        let machine = rig.vast.start(&order()).await.expect("given back");
        assert!(machine.pending && machine.tag == Some(tag()), "{changed}");
        let price = rig.there.world().rentals[&7000]["dph_total"].clone();
        assert_eq!(machine.price_per_hour, crate::money::price(&price));
        let found = rig.vast.look(&machine.id).await.expect("an answer");
        assert_eq!(found.expect("it is there").tag, Some(tag()), "{changed}");
    }
}

/// An extension writes the later end down, so that the credit has to reach for that too.
#[tokio::test]
async fn a_rental_with_a_later_end_uses_the_credit_until_then() {
    let rig = rig(world());
    let at = |hours: i64| Timestamp::from_second(STARTED + hours * 3600).expect("a time");
    let label = crate::label::Label::new(&tag(), false, at(2), Some("web")).text();
    rig.there.world().add_rental(5, &label);
    rig.there.world().add_rental(6, "");
    // At $0.3501 an hour, 20 hours and 2 are less than $10.50, and twice 20 are more.
    assert_eq!(rig.vast.lasts_until("6", at(20), agreed()).await, Ok(()));
    rig.vast.note_end("5", at(20)).await.expect("written");
    rig.vast.note_end("5", at(3)).await.expect("never earlier");
    let why = rig.vast.lasts_until("6", at(20), agreed()).await;
    assert_eq!(why.expect_err("credit").kind, FailureKind::NotSetUp);
    let found = rig.vast.find(&tag(), "US").await.expect("a list");
    assert_eq!((found.len(), found[0].pending), (1, true));
    rig.vast
        .note_end("6", at(20))
        .await
        .expect_err("somebody else's");
}

#[tokio::test]
async fn gone_is_only_what_vast_says_is_gone() {
    for says_not_found in [false, true] {
        let rig = rig(World {
            says_not_found,
            ..world()
        });
        let since = rig.clock.now();
        rig.there.world().add_rental(5, "");
        rig.there.world().rentals.get_mut(&5).expect("there")["actual_status"] = json!("stopped");
        rig.clock.pass(SignedDuration::from_hours(9));
        assert_eq!(rig.vast.is_gone("5", &[], since).await, Ok(false));
        rig.vast.end("5", &[]).await.expect("ended");
        rig.vast.end("5", &[]).await.expect("ended twice");
        assert_eq!(rig.vast.is_gone("5", &[], since).await, Ok(true));
        let just_now = rig.clock.now() - SignedDuration::from_mins(1);
        assert_eq!(rig.vast.is_gone("5", &[], just_now).await, Ok(false));
        rig.there.world().broken = Some("GET");
        rig.vast
            .is_gone("5", &[], since)
            .await
            .expect_err("nobody knows");
        rig.vast
            .end("5", &["a disk".to_owned()])
            .await
            .expect_err("not ours");
    }
}

#[tokio::test]
async fn a_part_of_the_list_is_no_list() {
    let rig = rig(world());
    for id in 1..=60 {
        rig.there.world().add_rental(id, "");
    }
    let label = crate::label::Label::new(&tag(), false, order().end, None).text();
    rig.there.world().add_rental(60, &label);
    let found = rig.vast.find(&tag(), "any").await.expect("three pages");
    assert_eq!(found[0].id, "60");
    assert_eq!(rig.there.world().count("GET /api/v1/instances/"), 3);
    rig.vast.mark_proved("60").await.expect("marked");
    rig.vast.mark_proved("60").await.expect("marked twice");
    let found = rig.vast.find(&tag(), "any").await.expect("three pages");
    assert!(!found[0].pending);
    // The rental of somebody else is never changed.
    rig.vast.mark_proved("5").await.expect_err("not ours");
    assert_eq!(rig.there.world().rentals[&5]["label"], "");
}

#[tokio::test]
async fn an_end_that_the_owner_or_the_credit_cuts_off_is_refused() {
    let rig = rig(world());
    rig.there.world().add_rental(5, "");
    let at = |hours: i64| Timestamp::from_second(STARTED + hours * 3600).expect("a time");
    assert_eq!(rig.vast.ends_from_inside("5").await, Ok(true));
    assert_eq!(rig.vast.lasts_until("5", at(20), agreed()).await, Ok(()));
    let why = rig.vast.lasts_until("5", at(100), agreed()).await;
    assert_eq!(why.expect_err("credit").kind, FailureKind::NotSetUp);
    let why = rig.vast.lasts_until("5", at(250), agreed()).await;
    assert_eq!(why.expect_err("the owner").kind, FailureKind::NoCapacity);
    // The price may not have been there yet when it was rented.
    let less = Usd::from_micros(350_099);
    let why = rig.vast.lasts_until("5", at(20), less).await;
    assert_eq!(why.expect_err("dearer").kind, FailureKind::NoCapacity);
    for (field, value) in [
        ("actual_status", json!("exited")),
        ("intended_status", json!("stopped")),
        ("is_bid", json!(true)),
        ("is_bid", Value::Null),
    ] {
        rig.there.world().add_rental(5, "");
        rig.there.world().rentals.get_mut(&5).expect("there")[field] = value;
        assert_eq!(rig.vast.ends_from_inside("5").await, Ok(false), "{field}");
    }
}

#[tokio::test]
async fn too_many_requests_are_waited_for_and_a_wrong_key_is_not() {
    let rig = rig(World {
        too_many: 2,
        ..world()
    });
    let from = rig.clock.now();
    assert_eq!(rig.vast.account_id().await, Ok("42".to_owned()));
    let waited = rig.clock.now().duration_since(from);
    assert_eq!(waited, SignedDuration::from_secs(6));
    rig.there.world().too_many = 1000;
    let failure = rig.vast.account_id().await.expect_err("busy");
    assert_eq!(failure.kind, FailureKind::RateLimited);
}

/// With a bid, at the price of the lowest one that wins. One that was outbid stands still and cannot end itself, so it
/// starts only while somebody watches it.
#[tokio::test]
async fn a_rental_with_a_bid_starts_only_while_it_is_watched() {
    let spot = |is_watched| Order {
        capacity: Capacity::Spot,
        wishes: Wishes {
            is_watched,
            ..order().wishes
        },
        ..order()
    };
    let mut there = world();
    there.offers[0]["min_bid"] = json!(0.3);
    let rig = rig(there);
    let refused = rig.vast.may_start(&spot(false)).await.expect_err("alone");
    assert_eq!(refused[0].kind, FailureKind::Unsupported);
    assert!(refused[0].message.contains("disk bills on"), "{refused:?}");
    rig.vast.start(&spot(false)).await.expect_err("alone");
    assert_eq!(rig.there.world().count(RENT), 0);

    let machine = rig.vast.start(&spot(true)).await.expect("started");
    let bid = |world: &World| {
        let mut asked = world.asked.iter();
        let (_, body) = asked.find(|(line, _)| line.starts_with(RENT))?;
        Some(body["price"].clone())
    };
    assert_eq!(bid(&rig.there.world()), Some(json!(0.3)));
    assert_eq!(rig.vast.ends_from_inside(&machine.id).await, Ok(true));
    rig.vast.mark_proved(&machine.id).await.expect("marked");
    assert_eq!(rig.vast.ends_from_inside(&machine.id).await, Ok(true));
    assert!(rig.vast.stands_still_when_taken() && rig.vast.notice_check().is_none());

    // Somebody bids more: it is there, does nothing, and bills for its disk.
    let id = machine.id.parse().expect("a number");
    rig.there.world().rentals.get_mut(&id).expect("there")["actual_status"] = json!("stopped");
    assert_eq!(rig.vast.look(&machine.id).await, Ok(None));
    assert_eq!(rig.vast.why_gone(&machine.id).await, Ok(WhyGone::TakenBack));
    let since = rig.clock.now();
    rig.clock.pass(SignedDuration::from_mins(10));
    assert_eq!(rig.vast.is_gone(&machine.id, &[], since).await, Ok(false));
    rig.vast.end(&machine.id, &[]).await.expect("ended");
    assert_eq!(rig.vast.is_gone(&machine.id, &[], since).await, Ok(true));
}

/// Only a person asks for a second start. Every request that really goes out is counted, and a refusal is heard by
/// everybody.
#[tokio::test]
async fn a_start_goes_out_once_and_each_request_is_counted() {
    let rig = rig(World {
        too_many_changes: 1,
        ..world()
    });
    let refused = rig.vast.start(&order()).await.expect_err("too many");
    assert_eq!(refused.kind, FailureKind::RateLimited);
    let asked = rig.there.world().asked.clone();
    let of = |is_change: bool| {
        let its = asked
            .iter()
            .filter(|(line, _)| is_change != (line.starts_with("GET") || line.starts_with("POST")));
        its.count()
    };
    assert_eq!(of(true), 1, "{asked:?}");
    let used = budget::used(rig.home.root(), &rig.clock);
    let last_minute = |name| {
        let its = used.iter().find(|its| its.bucket == name);
        its.map(|its| (its.last_minute as usize, its.refused_at.is_some()))
    };
    assert_eq!(last_minute("changes"), Some((1, true)));
    assert_eq!(last_minute("questions"), Some((of(false), false)));
    assert!(!Pace::of(&rig.home, "vast-ai", "default").rest().is_zero());
}
