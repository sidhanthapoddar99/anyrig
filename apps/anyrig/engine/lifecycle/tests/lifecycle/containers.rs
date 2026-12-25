//! Strangers' machines, each rented as a container that ends itself by a call from inside: one server alone and a
//! group. The container's first process is the real one, and only the provider behind it is the fake.

use anyrig_access::Access;
use anyrig_fake::{Market, Operation, Trouble};
use anyrig_lifecycle::{Outcome, Request, Size, Stop};
use anyrig_provider_contract::Address;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, Record},
    server::{LATE, ServerState},
};
use jiff::{SignedDuration, Timestamp};

use crate::rig::{HOURS, Rig, request};

const THREE: Size = Size {
    count: 3,
    at_least: 3,
};
const HOUR: SignedDuration = SignedDuration::from_hours(1);

fn rig(market: Market) -> Rig {
    let rig = Rig::new();
    rig.fake.be_a_market(market);
    rig
}

fn keyed() -> Request {
    Request {
        key: Some("one".to_owned()),
        ..request()
    }
}

async fn start(rig: &Rig, size: Option<Size>) -> Result<Vec<Record>, Refusal> {
    let (life, request) = (rig.life(), request());
    let group = life.start_group(&request, size, &Stop::default()).await?;
    Ok(group.servers)
}

/// The provider's ID of the server, and when the money for it ends.
fn there(rig: &Rig, id: &RecordId) -> (String, Timestamp) {
    let server = rig.server(id);
    (
        server.provider_id.expect("it was started"),
        server.reserved_end,
    )
}

/// The end that stands beside the rental at the provider.
fn noted(rig: &Rig, id: &RecordId) -> Option<Timestamp> {
    let all = rig.fake.held().into_iter();
    let mut its = all.filter(|one| one.tag.as_ref() == Some(id));
    its.next().expect("it is there").planned_end
}

/// What is set aside for it.
fn set_aside(rig: &Rig, id: &RecordId) -> u64 {
    let all = rig.records().into_iter();
    let mut its = all.filter_map(|record| match record.body {
        Body::Reservation(its) if its.server == *id => Some(its.amount.micros()),
        _ => None,
    });
    its.next().expect("money is set aside")
}

fn problems(rig: &Rig) -> Vec<Refusal> {
    let all = rig.snapshot().problems.into_iter();
    all.map(|one| one.refusal).collect()
}

#[tokio::test]
async fn one_and_a_group_prove_the_end_inside_and_end_themselves_at_it() {
    for size in [None, Some(THREE)] {
        let rig = rig(Market::default());
        let servers = start(&rig, size).await.expect("started");
        assert_eq!(servers.len(), size.map_or(1, |size| size.count as usize));
        for one in &servers {
            let server = one.server().expect("a server");
            assert_eq!(server.state, ServerState::Proved);
            assert_eq!(server.proved_end, Some(server.reserved_end));
        }
        assert_eq!(rig.recover().await, vec![Outcome::Fine; servers.len()]);
        rig.fake.pass_time(SignedDuration::from_hours(HOURS));
        assert_eq!(rig.fake.left(), []);
        assert_eq!(rig.recover().await, vec![Outcome::HadEnded; servers.len()]);
        rig.assert_settled();
    }
}

/// The provider never took the test of the call, so nothing would end it, and nobody gets in.
#[tokio::test]
async fn a_container_that_cannot_end_itself_never_counts_as_started() {
    let mut rig = rig(Market::default());
    rig.limits.boot = SignedDuration::from_secs(20);
    rig.fake.make_trouble(Operation::Start, Trouble::NoTimer);
    let why = start(&rig, None).await.expect_err("no end");
    assert_eq!(why.cause, Cause::NoConnection, "{}", why.message);
    rig.assert_settled();
}

/// The answer to a start does not say what it costs, so the price is held against what was agreed to for this one
/// server before it is proved. For a group that is not the sum of all.
#[tokio::test]
async fn a_price_that_rose_after_the_question_ends_one_and_each_of_a_group() {
    for size in [None, Some(THREE)] {
        let rig = rig(Market::default());
        let fake = rig.fake.clone();
        let mut life = rig.life();
        let rises = move |_| fake.raise_price();
        life.progress = &rises;
        let (request, stop) = (request(), Stop::default());
        let started = life.start_group(&request, size, &stop).await;
        let why = started.expect_err("it is dearer");
        assert!(why.message.contains("more than was agreed"), "{why:?}");
        rig.assert_settled();
    }
}

#[tokio::test]
async fn an_extension_is_noted_at_the_provider_before_the_end_inside_moves() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (there, old) = there(&rig, &id);
    // Without the note the end inside stays where it is.
    rig.fake
        .make_trouble(Operation::NoteEnd, Trouble::NotAllowed);
    let why = rig.life().extend(&id, old + HOUR).await;
    assert_eq!(why.expect_err("not noted").cause, Cause::EndNotProved);
    assert_eq!(
        (rig.fake.end_of(&there), noted(&rig, &id)),
        (Some(old), Some(old))
    );
    // With it, and when the move itself fails, what stands there is late and never early.
    rig.fake.refuse_next_move(&there);
    rig.life()
        .extend(&id, old + HOUR)
        .await
        .expect_err("not moved");
    assert_eq!(
        (rig.fake.end_of(&there), noted(&rig, &id)),
        (Some(old), Some(old + HOUR))
    );
    assert_eq!(rig.server(&id).proved_end, Some(old));
    assert_eq!(rig.recover().await, [Outcome::Fine]);

    let longer = rig.life().extend(&id, old + HOUR).await.expect("extended");
    let server = longer.record.server().expect("a server").clone();
    assert_eq!(server.proved_end, Some(old + HOUR));
    assert_eq!(rig.fake.end_of(&there), Some(old + HOUR));
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

/// Neither the owner of a machine nor its price waits for anyrig, and both are asked before money is set aside.
#[tokio::test]
async fn an_end_that_the_rental_does_not_live_to_see_changes_nothing() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (there, old) = there(&rig, &id);
    let before = set_aside(&rig, &id);
    rig.fake.be_a_market(Market {
        until: Some(old + HOUR / 2),
        ..Market::default()
    });
    let why = rig.life().extend(&id, old + HOUR).await;
    let why = why.expect_err("its owner takes it back");
    assert_eq!(why.cause, Cause::NoCapacity, "{why:?}");
    rig.fake.be_a_market(Market::default());
    rig.fake.raise_price();
    let why = rig.life().extend(&id, old + HOUR).await;
    assert!(why.expect_err("dearer").message.contains("agreed to"));
    assert_eq!(there_and_noted(&rig, &id, &there), (Some(old), Some(old)));
    assert_eq!(rig.server(&id).reserved_end, old);
    assert_eq!(set_aside(&rig, &id), before);
    rig.life().end(&id).await.expect("ended");
}

fn there_and_noted(
    rig: &Rig,
    id: &RecordId,
    there: &str,
) -> (Option<Timestamp>, Option<Timestamp>) {
    (rig.fake.end_of(there), noted(rig, id))
}

/// An extension that a kill cut in two is settled only once the rental is known to last until its new end.
#[tokio::test]
async fn a_half_done_extension_is_settled_with_the_same_questions() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (_, old) = there(&rig, &id);
    rig.store
        .write(|write| {
            let mut records = write.list(true)?.sound;
            let record = records.iter_mut().find(|one| one.id == id);
            if let Some(Body::Server(server)) = record.map(|one| &mut one.body) {
                server.reserved_end = old + HOUR;
            }
            records.iter().try_for_each(|one| write.put(one))
        })
        .expect("written");
    rig.fake
        .make_trouble(Operation::LastsUntil, Trouble::NoCapacity);
    let settled = rig.recover().await;
    assert!(
        matches!(settled.as_slice(), [Outcome::Unsettled(why)] if why.cause == Cause::NoCapacity),
        "{settled:?}"
    );
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    assert_eq!(rig.server(&id).proved_end, Some(old));
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn work_on_the_end_finds_a_rental_whose_address_has_changed() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (_, old) = there(&rig, &id);
    let access = Access::new(&rig.home, &id, rig.limits);
    let nobody = Address {
        host: "127.0.0.1".to_owned(),
        port: 9,
        user: "nobody".to_owned(),
    };
    access.point_at(&nobody).expect("written");
    rig.doors.as_ref().expect("doors").cut();
    rig.life().extend(&id, old + HOUR).await.expect("extended");
    rig.life().end(&id).await.expect("ended");
}

/// Its files would be lost, so before its end only a person ends it. Every look at the records names it.
#[tokio::test]
async fn a_rental_that_only_stands_still_is_named_and_kept_until_its_end() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (there, end) = there(&rig, &id);
    assert_eq!(problems(&rig), []);
    rig.fake.pause(&there, true);
    for _ in 0..2 {
        let settled = rig.recover().await;
        let [Outcome::NotRunning(why)] = settled.as_slice() else {
            panic!("{settled:?}");
        };
        assert!(why.fix.contains(&format!("anyrig down {id}")), "{why:?}");
        rig.fake.pass_time(HOUR);
    }
    let since = rig.server(&id).not_running_since;
    assert_eq!(
        since,
        Some(end - SignedDuration::from_hours(HOURS)),
        "the first look"
    );
    let named = problems(&rig);
    assert_eq!(named.len(), 1);
    assert!(
        named[0].message.contains("does not run any more"),
        "{named:?}"
    );
    assert!(
        named[0].fix.contains(&format!("anyrig down {id}")),
        "{named:?}"
    );
    let why = rig.life().extend(&id, end + HOUR).await;
    let why = why.expect_err("nothing would end it");
    assert!(why.fix.contains(&format!("anyrig down {id}")), "{why:?}");
    assert_eq!(rig.fake.left().len(), 1);

    rig.fake.pause(&there, false);
    assert_eq!(rig.recover().await, [Outcome::Fine]);
    assert_eq!(rig.server(&id).not_running_since, None);
    assert_eq!(problems(&rig), []);

    // Past its end it is ended like every other, because until then and no longer the money was agreed to.
    rig.fake.pause(&there, true);
    let left = end.duration_since(rig.server(&id).reserved_end - HOUR * 2);
    rig.fake.pass_time(left + LATE);
    assert!(matches!(
        rig.recover().await.as_slice(),
        [Outcome::NotRunning(_)]
    ));
    rig.fake.pass_time(SignedDuration::from_secs(1));
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_person_can_end_a_rental_that_only_stands_still() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    rig.fake.pause(&there(&rig, &id).0, true);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

/// The container goes on asking, and whoever looks hears that it should be gone.
#[tokio::test]
async fn an_end_that_the_provider_does_not_take_is_named_until_it_is_ended() {
    let rig = rig(Market::default());
    let id = rig.start(&request()).await;
    let (there, _) = there(&rig, &id);
    rig.fake.refuse_calls(&there, true);
    rig.fake.pass_time(SignedDuration::from_hours(HOURS) + LATE);
    let began = std::time::Instant::now();
    while rig.fake.times_asked(&there) < 3 {
        assert!(began.elapsed().as_secs() < 20, "it does not go on asking");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(rig.fake.left().len(), 1);
    rig.fake.pass_time(SignedDuration::from_secs(1));
    let named = problems(&rig);
    assert_eq!(named.len(), 1);
    assert!(
        named[0].message.contains("should have ended 10m"),
        "{named:?}"
    );
    assert!(
        named[0].fix.contains(&format!("anyrig down {id}")),
        "{named:?}"
    );
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

/// Where a type is one certain machine, a second server of it could never come up, and the first would be paid for.
#[tokio::test]
async fn a_group_of_one_certain_machine_is_refused_before_anything_is_set_aside() {
    let rig = rig(Market {
        sells_once: true,
        ..Market::default()
    });
    let request = request();
    let quote = rig.life().quote_group(&request, Some(THREE)).await;
    let why = quote.expect_err("there is only one");
    assert_eq!(why.cause, Cause::NoCapacity, "{why:?}");
    assert_eq!(start(&rig, Some(THREE)).await, Err(why));
    assert_eq!((rig.fake.starts(), rig.records()), (0, Vec::new()));
}

/// The machine is off the list once it is rented, and the program that lost the answer still gets its server.
#[tokio::test]
async fn a_repeated_request_gets_the_machine_that_is_off_the_list_now() {
    let rig = rig(Market {
        sells_once: true,
        ..Market::default()
    });
    let id = rig.start(&keyed()).await;
    assert_eq!(rig.provider.offers("nowhere-1").await, Ok(Vec::new()));
    let quote = rig.life().quote(&keyed()).await.expect("a quote");
    assert!(quote.is_reused && quote.record.id == id);
    let again = rig.life().start(&keyed()).await.expect("the same");
    assert!(again.is_reused && again.record.id == id);
    let why = rig.life().start(&request()).await.expect_err("sold");
    assert_eq!(why.cause, Cause::WrongRegion);
    assert_eq!(rig.fake.starts(), 1);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}
