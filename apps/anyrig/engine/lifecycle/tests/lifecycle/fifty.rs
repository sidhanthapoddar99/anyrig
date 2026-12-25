//! Fifty servers for an hour, under the limits that AWS publishes. It fails when a part of the plan of calls breaks:
//! the one look at all servers, the wait before a start, or the room that is kept for ends.

use std::time::Duration;

use anyrig_base::clock::Clock;
use anyrig_fake::{Operation, REGION, Trouble};
use anyrig_lifecycle::{Look, Outcome, Request};
use anyrig_types::{cause::Cause, id::RecordId};
use jiff::SignedDuration;

use crate::{
    races::{together, wait_for},
    rig::{Rig, request},
};

const SERVERS: usize = 50;
const THREADS: usize = 5;
/// How many screens look at everything on the account.
const READERS: usize = 10;
/// The time between two looks of the background service.
const BETWEEN_LOOKS: SignedDuration = SignedDuration::from_mins(5);
const LOOKS: usize = 12;

/// What AWS allows for the calls that stand behind each of these: at once, and more in a minute.
const LIMITS: [(Operation, u32, u32); 10] = [
    (Operation::Start, 5, 120),
    (Operation::End, 100, 300),
    (Operation::Look, 500, 30_000),
    (Operation::Address, 500, 30_000),
    (Operation::IsGone, 500, 30_000),
    (Operation::LookMany, 100, 6_000),
    (Operation::Find, 50, 600),
    (Operation::Everything, 50, 600),
    (Operation::ProveEnd, 100, 1_200),
    (Operation::MarkProved, 100, 600),
];

/// The calls that an end needs.
const FOR_ENDS: [Operation; 5] = [
    Operation::End,
    Operation::IsGone,
    Operation::Look,
    Operation::Find,
    Operation::ProveEnd,
];

fn rig() -> Rig {
    let mut rig = Rig::new();
    // The old ones let go of their folder first.
    rig.doors = None;
    rig.doors = Some(rig.fake.answer_ssh(SERVERS));
    rig.fake.count();
    for (on, size, per_minute) in LIMITS {
        rig.fake.allow(on, size, per_minute);
    }
    rig
}

fn two_hours() -> Request {
    Request {
        time: SignedDuration::from_hours(2),
        ..request()
    }
}

fn start(rig: &Rig) -> RecordId {
    wait_for(rig.start(&two_hours()))
}

fn end(rig: &Rig, id: &RecordId) {
    wait_for(rig.life().end(id)).expect("ended");
}

fn an_hour(is_shared: bool) {
    let rig = rig();
    if is_shared {
        rig.fake.share_limits();
    }
    let started = together(&rig, THREADS, |rig, _| {
        let all = (0..SERVERS / THREADS).map(|_| start(rig));
        all.collect::<Vec<_>>()
    });
    let mut open: Vec<_> = started.into_iter().flatten().collect();
    assert_eq!((open.len(), rig.fake.refused()), (SERVERS, 0));
    let waited = rig.fake.longest_wait(Operation::Start);
    assert!(waited > Duration::ZERO, "fifty starts do not go at once");

    for look in 1..=LOOKS {
        rig.fake.pass_time(BETWEEN_LOOKS);
        let asked = |on| rig.fake.calls(on);
        let before = [Operation::LookMany, Operation::Look, Operation::IsGone].map(asked);
        let outcomes = wait_for(rig.recover());
        assert_eq!(outcomes, vec![Outcome::Fine; open.len()]);
        let after = [Operation::LookMany, Operation::Look, Operation::IsGone].map(asked);
        let [many, one, gone] = before;
        assert_eq!(after, [many + 1, one, gone], "one question for all of them");
        for _ in 0..READERS {
            let all = wait_for(rig.provider.everything(REGION)).expect("a list");
            assert_eq!(all.len(), open.len());
        }
        if look % 2 == 0 {
            end(&rig, &open.remove(0));
            open.push(start(&rig));
        }
    }

    // All fifty at one moment. With half of the limit gone that is every call that the provider then allows, so the
    // end of a moment ago has to be forgotten first.
    rig.fake.pass_time(SignedDuration::from_secs(1));
    for id in &open {
        end(&rig, id);
    }
    rig.assert_settled();
    assert_eq!(rig.fake.refused(), 0, "the provider refused a call");
    for on in FOR_ENDS {
        let waited = rig.fake.longest_wait(on);
        assert!(waited < Duration::from_secs(5), "{on:?} waited {waited:?}");
    }
}

#[test]
fn fifty_servers_for_an_hour_get_no_refusal_and_no_end_waits() {
    an_hour(false);
}

#[test]
fn neither_do_they_while_another_program_uses_half_of_every_limit() {
    an_hour(true);
}

/// The answer to one question for all of them decides about none: whichever it leaves out is asked about alone.
#[test]
fn a_short_answer_ends_nothing_and_closes_nothing() {
    let rig = Rig::new();
    let ids: Vec<_> = (0..3).map(|_| wait_for(rig.start(&request()))).collect();
    let provider_id = rig.server(&ids[1]).provider_id.expect("an ID");
    rig.fake.count();
    // Without its tag the provider shows another server than the proof names.
    rig.fake.take_tag(&provider_id);
    let gone = rig.fake.calls(Operation::IsGone);
    assert_eq!(wait_for(rig.recover()), vec![Outcome::Fine; 3]);
    assert_eq!(
        rig.fake.calls(Operation::IsGone),
        gone + 1,
        "only the one that looked different was asked about"
    );
    // One that ended is missing, and only the exact question closes its record.
    rig.fake.end_in_console(&provider_id);
    let outcomes = wait_for(rig.recover());
    let went_early = |one: &&Outcome| **one == Outcome::WentEarly;
    assert_eq!(
        (outcomes.len(), outcomes.iter().filter(went_early).count()),
        (3, 1)
    );
    assert!(rig.server(&ids[1]).gone_at.is_some());
    // The whole answer is lost, and each server is asked about alone.
    rig.fake.make_trouble(Operation::LookMany, Trouble::Offline);
    assert_eq!(wait_for(rig.recover()), vec![Outcome::Fine; 2]);
    for id in [&ids[0], &ids[2]] {
        wait_for(rig.life().end(id)).expect("ended");
    }
    rig.assert_settled();
}

/// A look may have to wait for its turn. The server that nothing else ends any more does not wait with it.
#[test]
fn an_overdue_end_stands_behind_no_look() {
    let rig = Rig::new();
    let long = Request {
        time: SignedDuration::from_hours(20),
        ..request()
    };
    let ids: Vec<_> = (0..2).map(|_| wait_for(rig.start(&long))).collect();
    let overdue = start(&rig);
    let provider_id = rig.server(&overdue).provider_id.expect("an ID");
    rig.fake.break_timer(&provider_id);
    rig.fake.pass_time(SignedDuration::from_hours(3));
    // One look goes at once, and the next one waits for a minute.
    rig.fake.allow(Operation::LookMany, 2, 1);
    wait_for(rig.provider.look_many(REGION, &[])).expect("a list");
    let began = rig.fake.now();
    assert_eq!(
        wait_for(rig.recover()),
        [Outcome::Ended, Outcome::Fine, Outcome::Fine]
    );
    let waited = rig.fake.longest_wait(Operation::LookMany);
    assert!(
        waited > Duration::from_secs(30),
        "the look waited {waited:?}"
    );
    let gone_at = rig.server(&overdue).gone_at.expect("it is gone");
    assert!(gone_at.duration_since(began) < SignedDuration::from_secs(5));
    for id in &ids {
        end(&rig, id);
    }
    rig.assert_settled();
}

/// One question asks about all of them. The one that it says nothing about is asked about alone, and only it.
#[tokio::test]
async fn one_of_several_without_an_answer_hides_no_other() {
    let rig = Rig::new();
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(rig.start(&request()).await);
    }
    let silent = rig.server(&ids[1]).provider_id.expect("an ID");
    rig.fake.keep_quiet_about(&silent, true);
    let look = Look {
        answer: Duration::from_millis(1500),
        without: &[],
    };
    let (recovered, rest) = rig.life().recover_ends(look).await.expect("settled");
    assert_eq!(recovered, [], "nothing has to end");
    let recovered = rig.life().recover_rest(rest, look).await.expect("looked");
    assert_eq!(recovered.len(), 3);
    for one in recovered {
        match one.outcome {
            Outcome::Fine => assert_ne!(one.id, ids[1].as_str()),
            Outcome::NoAnswer(_) => assert_eq!(one.id, ids[1].as_str()),
            other => panic!("{other:?}"),
        }
    }
    rig.fake.keep_quiet_about(&silent, false);
    for id in &ids {
        rig.life().end(id).await.expect("ended");
    }
    rig.assert_settled();
}

/// A provider that asks to slow down does not hear one more question for each server, and nobody calls a server well
/// that was not seen.
#[tokio::test]
async fn too_many_requests_to_the_one_look_bring_no_question_for_each() {
    for on in [Operation::LookMany, Operation::Account] {
        let rig = Rig::new();
        let mut ids = Vec::new();
        for _ in 0..3 {
            ids.push(rig.start(&request()).await);
        }
        rig.fake.count();
        for _ in 0..50 {
            rig.fake.make_trouble(on, Trouble::TooManyRequests);
        }
        let outcomes = rig.recover().await;
        let is_limited = |one: &Outcome| matches!(one, Outcome::NoAnswer(why) if why.cause == Cause::RateLimited);
        assert!(
            outcomes.len() == 3 && outcomes.iter().all(is_limited),
            "{on:?}: {outcomes:?}"
        );
        assert_eq!(rig.fake.calls(on), 1, "one question for all of them");
        assert_eq!(rig.fake.calls(Operation::IsGone), 0, "{on:?}");
        assert_eq!(rig.fake.calls(Operation::Look), 0, "{on:?}");
        // Nor does an end wait for it.
        rig.fake.forget_troubles();
        for id in &ids {
            rig.life().end(id).await.expect("ended");
        }
        rig.assert_settled();
    }
}
