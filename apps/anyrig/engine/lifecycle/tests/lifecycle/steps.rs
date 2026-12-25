//! What a start, an extend and an end do when nothing goes wrong, and what they refuse.

use anyrig_base::clock::Clock;
use anyrig_fake::{PRICE, REGION};
use anyrig_inventory::standing::Standing;
use anyrig_lifecycle::{Ended, Outcome};
use anyrig_types::{cause::Cause, money::Usd, record::Body, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

#[tokio::test]
async fn a_server_starts_ends_and_leaves_one_complete_record() {
    let rig = Rig::new();
    let started = rig.life().start(&request()).await.expect("started");
    assert!(!started.is_reused);
    let record = started.record;
    let server = rig.server(&record.id);
    assert_eq!(server.state, ServerState::Proved);
    assert_eq!(server.proved_end, Some(rig.end_time(HOURS)));
    assert_eq!(rig.fake.left().len(), 1);
    assert_eq!(rig.recover().await, [Outcome::Fine]);

    rig.fake.pass_time(SignedDuration::from_mins(90));
    rig.life().end(&record.id).await.expect("ended");
    rig.assert_settled();
    let server = rig.server(&record.id);
    assert_eq!(server.state, ServerState::Gone);
    assert!(
        server.provider_id.is_some() && server.started_at.is_some() && server.gone_at.is_some()
    );
    assert_eq!(rig.spent(), rig.fake.bill());
    assert_eq!(rig.spent(), Usd::from_micros(PRICE.micros() * 3 / 2));
    let kinds: Vec<_> = rig.records().iter().map(|r| r.kind()).collect();
    assert_eq!(kinds.len(), 2, "one server and one reservation: {kinds:?}");

    rig.life()
        .end(&record.id)
        .await
        .expect("ending it again succeeds");
}

#[tokio::test]
async fn a_server_nobody_ends_ends_itself_and_is_counted() {
    let rig = Rig::new();
    rig.life().start(&request()).await.expect("started");
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 3));
    assert_eq!(rig.fake.left(), []);
    assert_eq!(rig.recover().await, [Outcome::HadEnded]);
    rig.assert_settled();
    assert_eq!(rig.spent(), rig.fake.bill());
}

#[tokio::test]
async fn an_extend_reserves_first_and_moves_the_proved_end() {
    let rig = Rig::new();
    let id = rig.start(&request()).await;
    let later = rig.end_time(HOURS + 2);
    let longer = rig.life().extend(&id, later).await.expect("extended");
    assert_eq!(
        longer.record.server().expect("a server").proved_end,
        Some(later)
    );
    let reserved = rig.records().into_iter().find_map(|r| match r.body {
        Body::Reservation(r) => Some(r.amount),
        _ => None,
    });
    assert_eq!(reserved, Some(Usd::from_micros(PRICE.micros() * 6)));
    let refusal = rig
        .life()
        .extend(&id, rig.end_time(1))
        .await
        .expect_err("an earlier end");
    assert_eq!(refusal.cause, Cause::Usage);
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_start_over_the_limit_never_asks_the_provider() {
    let rig = Rig::new();
    let refusal = rig
        .life()
        .start(&anyrig_lifecycle::Request {
            max_usd: Usd::parse("1"),
            ..request()
        })
        .await
        .expect_err("four hours cost more");
    assert_eq!(refusal.cause, Cause::CapReached);
    assert_eq!(rig.fake.starts(), 0);
    assert_eq!(rig.records(), []);
}

#[tokio::test]
async fn an_unknown_region_type_or_server_is_refused() {
    let rig = Rig::new();
    let elsewhere = anyrig_lifecycle::Request {
        region: "mars-1".to_owned(),
        ..request()
    };
    assert_eq!(
        rig.life()
            .start(&elsewhere)
            .await
            .expect_err("no such region")
            .cause,
        Cause::WrongRegion
    );
    let huge = anyrig_lifecycle::Request {
        server_type: "huge".to_owned(),
        region: REGION.to_owned(),
        ..request()
    };
    assert_eq!(
        rig.life()
            .start(&huge)
            .await
            .expect_err("no such type")
            .cause,
        Cause::WrongRegion
    );
    let id = "rec_00000000000000000000000000".parse().expect("an ID");
    assert_eq!(
        rig.life().end(&id).await.expect_err("no such server").cause,
        Cause::NotFound
    );
    assert_eq!(
        rig.life()
            .extend(&id, rig.end_time(9))
            .await
            .expect_err("no such server")
            .cause,
        Cause::NotFound
    );
    assert_eq!(rig.fake.starts(), 0);
}

#[tokio::test]
async fn a_server_that_went_before_its_end_says_so_and_costs_the_most_it_can() {
    // Found by the next command, and by a person who ends it.
    for by_hand in [false, true] {
        let rig = Rig::new();
        let id = rig.start(&request()).await;
        rig.fake.pass_time(SignedDuration::from_mins(90));
        let provider_id = rig.server(&id).provider_id.expect("an ID");
        rig.fake.end_in_console(&provider_id);
        rig.fake.finish_deletions();
        rig.fake.pass_time(SignedDuration::from_mins(30));
        if by_hand {
            let ended = rig.life().end(&id).await;
            assert_eq!(ended.expect("gone"), Ended::Before);
        } else {
            assert_eq!(rig.recover().await, [Outcome::WentEarly]);
        }
        rig.assert_settled();
        let server = rig.server(&id);
        assert!(server.is_end_unknown);
        assert!(server.gone_at < server.proved_end);
        assert_eq!(rig.spent(), Usd::from_micros(PRICE.micros() * 2));
        let shown = &rig.snapshot().servers[0];
        let standing = Standing::of(shown, rig.fake.now());
        assert_eq!(standing, Standing::GoneEarly);
    }
}
