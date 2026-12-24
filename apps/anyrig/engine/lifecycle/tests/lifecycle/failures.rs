//! The provider answers late, twice, wrongly or not at all.

use anyrig_fake::{Operation, Trouble};
use anyrig_lifecycle::Outcome;
use anyrig_types::{cause::Cause, money::Usd, server::ServerState};
use jiff::SignedDuration;

use crate::rig::{HOURS, Rig, request};

#[tokio::test]
async fn a_clear_no_starts_nothing_and_costs_nothing() {
    for (trouble, cause) in [
        (Trouble::QuotaFull, Cause::QuotaFull),
        (Trouble::NoCapacity, Cause::NoCapacity),
        (Trouble::TooManyRequests, Cause::RateLimited),
        (Trouble::LoginExpired, Cause::LoginExpired),
        (Trouble::NoLogin, Cause::NoLogin),
        (Trouble::NotAllowed, Cause::NotAllowed),
        (Trouble::Offline, Cause::Unreachable),
    ] {
        let rig = Rig::new();
        rig.fake.make_trouble(Operation::Start, trouble);
        let refusal = rig.life().start(&request()).await.expect_err("refused");
        assert_eq!(refusal.cause, cause, "{trouble:?}");
        rig.assert_settled();
        assert_eq!(rig.spent(), Usd::ZERO);
    }
}

#[tokio::test]
async fn a_lost_answer_does_not_lose_the_server() {
    let rig = Rig::new();
    rig.fake.make_trouble(Operation::Start, Trouble::LostAnswer);
    let id = rig
        .life()
        .start(&request())
        .await
        .expect("found by its tag")
        .id;
    assert_eq!(rig.fake.starts(), 1, "it never starts a second one");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_server_that_shows_up_late_is_found_and_ended() {
    let rig = Rig::new();
    rig.fake
        .make_trouble(Operation::Start, Trouble::ShowsUpLate { minutes: 5 });
    let refusal = rig
        .life()
        .start(&request())
        .await
        .expect_err("nobody can tell");
    assert_eq!(refusal.cause, Cause::CannotTell);
    rig.assert_nothing_lost();
    let waiting = rig.recover().await;
    assert!(
        matches!(waiting.as_slice(), [Outcome::Unsettled(r)] if r.cause == Cause::CannotTell),
        "{waiting:?}"
    );
    rig.fake.pass_time(SignedDuration::from_mins(5));
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_server_without_its_timer_is_ended_at_once() {
    let rig = Rig::new();
    rig.fake.make_trouble(Operation::Start, Trouble::NoTimer);
    let refusal = rig.life().start(&request()).await.expect_err("no proof");
    assert_eq!(refusal.cause, Cause::EndNotProved);
    rig.assert_settled();
}

#[tokio::test]
async fn a_proof_that_cannot_be_read_ends_the_server_too() {
    let rig = Rig::new();
    rig.fake
        .make_trouble(Operation::ProveEnd, Trouble::LostAnswer);
    assert_eq!(
        rig.life()
            .start(&request())
            .await
            .expect_err("no proof")
            .cause,
        Cause::EndNotProved
    );
    rig.assert_settled();
}

#[tokio::test]
async fn a_failed_proof_and_a_failed_end_say_that_it_may_still_run() {
    let rig = Rig::new();
    rig.fake.make_trouble(Operation::Start, Trouble::NoTimer);
    rig.fake.make_trouble(Operation::End, Trouble::Offline);
    let refusal = rig
        .life()
        .start(&request())
        .await
        .expect_err("no proof and no end");
    assert_eq!(refusal.cause, Cause::CannotTell);
    assert_eq!(rig.fake.left().len(), 1);
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn a_deletion_that_hangs_keeps_the_record_open() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    for _ in 0..30 {
        rig.fake.make_trouble(Operation::End, Trouble::Hangs);
    }
    assert_eq!(
        rig.life().end(&id).await.expect_err("it hangs").cause,
        Cause::CannotTell
    );
    assert_eq!(rig.server(&id).state, ServerState::Ending);
    rig.assert_nothing_lost();
    rig.fake.finish_deletions();
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
}

#[tokio::test]
async fn an_end_whose_answers_are_lost_still_ends() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake.make_trouble(Operation::End, Trouble::LostAnswer);
    rig.life().end(&id).await.expect("ended");
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake
        .make_trouble(Operation::IsGone, Trouble::LostAnswer);
    assert_eq!(
        rig.life().end(&id).await.expect_err("not confirmed").cause,
        Cause::CannotTell
    );
    assert_eq!(
        rig.server(&id).state,
        ServerState::Ending,
        "no answer is not a yes"
    );
    rig.life().end(&id).await.expect("confirmed now");
    rig.assert_settled();
}

#[tokio::test]
async fn a_replacement_with_the_same_name_and_tag_is_never_touched() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    let provider_id = rig.server(&id).provider_id.expect("an ID");
    let other = rig.fake.replace(&provider_id);
    rig.life().end(&id).await.expect("ours is gone");
    assert_eq!(rig.fake.left(), []);
    assert_eq!(
        rig.fake.disks().len(),
        1,
        "the disk of {other} is still there"
    );
    assert!(
        !rig.server(&id)
            .parts
            .iter()
            .any(|disk| rig.fake.disks().contains(disk))
    );
}

#[tokio::test]
async fn a_copied_tag_never_ends_somebody_elses_server() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake
        .copy_tag(&rig.server(&id).provider_id.expect("an ID"));
    rig.life().end(&id).await.expect("ours has its own ID");
    assert_eq!(rig.fake.left(), []);
    assert_eq!(rig.fake.disks().len(), 1, "the other server's disk");
}

#[tokio::test]
async fn an_extra_disk_survives_the_end() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    let extra = rig
        .fake
        .add_disk(&rig.server(&id).provider_id.expect("an ID"));
    rig.life().end(&id).await.expect("ended");
    assert_eq!(rig.fake.disks(), [extra]);
}

#[tokio::test]
async fn another_account_behind_the_same_profile_closes_nothing() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake.switch_account("account-2");
    assert_eq!(
        rig.life()
            .end(&id)
            .await
            .expect_err("another account")
            .cause,
        Cause::NotOurs
    );
    let recovered = rig.recover().await;
    assert!(
        matches!(recovered.as_slice(), [Outcome::Unsettled(r)] if r.cause == Cause::NotOurs),
        "{recovered:?}"
    );
    assert_eq!(
        rig.server(&id).state,
        ServerState::Proved,
        "an empty list from there means nothing"
    );
    rig.fake.switch_account("account-1");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn an_extend_that_is_refused_keeps_the_old_end() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    let old = rig.server(&id).proved_end;
    rig.fake
        .make_trouble(Operation::MoveEnd, Trouble::NotAllowed);
    let refusal = rig
        .life()
        .extend(&id, rig.end_time(HOURS + 2))
        .await
        .expect_err("refused");
    assert_eq!(refusal.cause, Cause::EndNotProved);
    assert_eq!(rig.server(&id).proved_end, old);
    // A lost answer is another case: the server was asked, and it says what it holds.
    rig.fake
        .make_trouble(Operation::MoveEnd, Trouble::LostAnswer);
    rig.life()
        .extend(&id, rig.end_time(HOURS + 3))
        .await
        .expect("it did move");
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}

#[tokio::test]
async fn a_server_that_outlives_its_own_end_is_ended_and_counted_in_full() {
    let rig = Rig::new();
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake
        .break_timer(&rig.server(&id).provider_id.expect("an ID"));
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 3));
    assert_eq!(rig.fake.left().len(), 1, "it still runs");
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    rig.assert_settled();
    assert_eq!(rig.spent(), rig.fake.bill());
}

#[tokio::test]
async fn a_damaged_record_stops_every_start_and_no_end() {
    let rig = Rig::new();
    let damaged = rig.life().start(&request()).await.expect("started").id;
    let other = rig.life().start(&request()).await.expect("started").id;
    let database = rusqlite::Connection::open(rig.home.database()).expect("the database opens");
    database
        .execute(
            "UPDATE records SET body = '{}' WHERE id = ?1",
            [damaged.as_str()],
        )
        .expect("damaged");

    assert_eq!(
        rig.life()
            .start(&request())
            .await
            .expect_err("no start")
            .cause,
        Cause::RecordDamaged
    );
    assert_eq!(rig.fake.starts(), 2, "the provider was not asked");
    rig.life().end(&other).await.expect("another server ends");
    rig.life()
        .end(&damaged)
        .await
        .expect("its own server ends too");
    assert_eq!(rig.fake.left(), []);
    assert_eq!(rig.fake.disks(), Vec::<String>::new());
    // What it cost is still not known, so nobody can tell what is left of the cap.
    let refusal = rig.life().start(&request()).await.expect_err("no start");
    assert_eq!(refusal.cause, Cause::RecordDamaged);
    rig.fake.pass_time(SignedDuration::from_hours(25));
    let id = rig
        .life()
        .start(&request())
        .await
        .expect("it counts no more")
        .id;
    rig.life().end(&id).await.expect("ended");
}

#[tokio::test]
async fn a_disk_that_stays_after_the_own_end_is_deleted_and_counted() {
    let rig = Rig::new();
    rig.fake.let_disks_stay();
    let id = rig.life().start(&request()).await.expect("started").id;
    rig.fake.pass_time(SignedDuration::from_hours(HOURS + 30));
    assert_eq!(rig.fake.left(), [], "the server ended by itself");
    assert_eq!(
        rig.fake.disks(),
        rig.server(&id).parts,
        "and its disk still bills"
    );
    assert_eq!(rig.recover().await, [Outcome::Ended]);
    // This checks too that no less was written down than was billed.
    rig.assert_settled();
}
