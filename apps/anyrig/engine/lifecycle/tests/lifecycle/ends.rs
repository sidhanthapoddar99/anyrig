//! Clouds that hold only some ends: one server, a group and the server of a job are all refused before anything is
//! asked, and all get the end that the cloud really keeps. Only over the fake, which can be like any of them.

use std::time::Duration;

use anyrig_base::random;
use anyrig_fake::{HeldEnds, Operation, Trouble};
use anyrig_lifecycle::{AtWork, Look, Outcome, Request, Size, Stop};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    record::{Body, Record},
    server::{Server, ServerState},
};
use jiff::{SignedDuration, Timestamp};

use crate::rig::{Rig, request};

const THREE: Size = Size {
    count: 3,
    at_least: 3,
};

/// One server alone, the server of a job, and a group.
fn kinds(time: SignedDuration) -> [(Request, Option<Size>); 3] {
    let job = random::record_id(Timestamp::UNIX_EPOCH).expect("an ID");
    let alone = Request { time, ..request() };
    let of_a_job = Request {
        job: Some(job),
        ..alone.clone()
    };
    [
        (alone.clone(), None),
        (of_a_job, None),
        (alone, Some(THREE)),
    ]
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

fn minutes(time: i64) -> SignedDuration {
    SignedDuration::from_mins(time)
}

/// It is 12:34:40 on the first day of the year.
fn rig(limits: HeldEnds) -> Rig {
    let rig = Rig::new();
    rig.fake.hold_only(limits);
    let time = SignedDuration::from_secs((12 * 60 + 34) * 60 + 40);
    rig.fake.pass_time(time);
    rig
}

/// Starts it, and gives what was written down of each server.
async fn started(rig: &Rig, (request, size): &(Request, Option<Size>)) -> Vec<Server> {
    let quote = rig
        .life()
        .quote_group(request, *size)
        .await
        .expect("a quote");
    let stop = Stop::default();
    let group = rig.life().start_group(request, *size, &stop).await;
    let group = group.expect("it starts");
    let servers = |all: &[Record]| -> Vec<Server> {
        all.iter().filter_map(Record::server).cloned().collect()
    };
    let (seen, here) = (servers(&quote.servers), servers(&group.servers));
    let ends = |all: &[Server]| -> Vec<_> { all.iter().map(|one| one.reserved_end).collect() };
    assert_eq!(ends(&seen), ends(&here), "the person saw the same end");
    here
}

async fn refused(rig: &Rig, (request, size): &(Request, Option<Size>)) -> Refusal {
    let quote = rig.life().quote_group(request, *size).await;
    let quote = quote.expect_err("before a person agrees");
    let stop = Stop::default();
    let start = rig.life().start_group(request, *size, &stop).await;
    assert_eq!(start.expect_err("no start"), quote);
    assert_eq!(rig.records(), [], "no money was set aside");
    assert_eq!(rig.fake.starts(), 0);
    quote
}

async fn end_all(rig: &Rig) {
    for record in rig.records() {
        if record.server().is_some() && record.is_open() {
            rig.life().end(&record.id).await.expect("ended");
        }
    }
    rig.assert_settled();
}

#[tokio::test]
async fn an_end_that_is_too_near_or_too_far_is_refused_before_anything_is_set_aside() {
    for (limits, time, says) in [
        (HeldEnds::DAILY, minutes(24 * 60), "more than 23h 00m ahead"),
        (
            HeldEnds::HOURLY,
            minutes(69),
            "less than 1h 10m ahead, and this one is 1h 09m",
        ),
        (HeldEnds::HOURLY, minutes(50 * 60), "more than 2d 0h ahead"),
    ] {
        for kind in kinds(time) {
            let why = refused(&rig(limits), &kind).await;
            assert_eq!(why.cause, Cause::Usage);
            assert!(why.message.contains(says), "{why:?}");
        }
    }
}

/// The hours count from the begin of the server. On the clock, 70 minutes from 12:34 would end at 13:00.
#[tokio::test]
async fn whole_hours_count_from_the_start_and_the_money_reaches_to_the_latest_of_them() {
    for (time, reaches, ends) in [
        (70, "2026-01-01T13:44:40Z", "2026-01-01T13:39:40Z"),
        (129, "2026-01-01T13:44:40Z", "2026-01-01T13:39:40Z"),
        (130, "2026-01-01T14:44:40Z", "2026-01-01T14:39:40Z"),
    ] {
        for kind in kinds(minutes(time)) {
            let rig = rig(HeldEnds::HOURLY);
            let its_job = kind.0.job.clone();
            let at_work = its_job.map(|job| AtWork::begin(&rig.home, job).expect("free"));
            for server in started(&rig, &kind).await {
                assert_eq!(server.reserved_end, at(reaches), "{time}");
                assert_eq!(server.proved_end, Some(at(ends)), "{time}");
            }
            // A look takes what is up to one step sooner for the same end.
            let outcomes = rig.recover().await;
            assert!(
                outcomes.iter().all(|one| *one == Outcome::Fine),
                "{outcomes:?}"
            );
            end_all(&rig).await;
            drop(at_work);
        }
    }
}

#[tokio::test]
async fn a_later_end_is_whole_hours_after_the_old_one() {
    let rig = rig(HeldEnds::HOURLY);
    let [alone, ..] = kinds(minutes(70));
    let id = rig.start(&alone.0).await;
    let old = at("2026-01-01T13:39:40Z");
    let spent = rig.spent();
    let short = rig.life().extend(&id, old + minutes(59)).await;
    let short = short.expect_err("less than an hour");
    assert_eq!(short.cause, Cause::Usage);
    assert!(
        short.message.contains("only by steps of 1h 00m"),
        "{short:?}"
    );
    let same = rig.life().quote_extension(&id, old).expect_err("no later");
    assert_eq!(same.message, "It already runs that long");
    let years = rig.life().extend(&id, old + minutes(9000 * 60)).await;
    assert_eq!(years.expect_err("too far").cause, Cause::Usage);
    assert_eq!(rig.spent(), spent, "none of them set money aside");
    for (more, end) in [
        (60, "2026-01-01T14:39:40Z"),
        (119, "2026-01-01T15:39:40Z"),
        (20 * 60, "2026-01-02T11:39:40Z"),
    ] {
        let old = rig.server(&id).proved_end.expect("an end");
        let quote = rig.life().quote_extension(&id, old + minutes(more));
        let quote = quote.expect("a quote").record;
        let longer = rig.life().extend(&id, old + minutes(more)).await;
        let longer = longer.expect("it moves").record;
        let ends = |record: &Record| record.server().map(|its| its.reserved_end);
        assert_eq!(
            (ends(&quote), ends(&longer)),
            (Some(at(end)), Some(at(end)))
        );
        assert_eq!(rig.server(&id).proved_end, Some(at(end)), "{more}");
    }
    end_all(&rig).await;
}

/// It has a quarter of an hour left, so the shortest time of a new server would refuse one hour more.
#[tokio::test]
async fn a_server_that_ends_soon_can_still_get_one_more_hour() {
    let rig = rig(HeldEnds::HOURLY);
    let [alone, ..] = kinds(minutes(70));
    let id = rig.start(&alone.0).await;
    let old = rig.server(&id).proved_end.expect("an end");
    rig.fake.pass_time(minutes(50));
    let longer = rig.life().extend(&id, old + minutes(60)).await;
    longer.expect("it moves");
    assert_eq!(rig.server(&id).proved_end, Some(old + minutes(60)));
    end_all(&rig).await;
}

#[tokio::test]
async fn full_minutes_count_on_the_clock_for_every_kind_of_start() {
    for kind in kinds(minutes(120)) {
        let rig = rig(HeldEnds::DAILY);
        let (request, size) = &kind;
        let quote = rig
            .life()
            .quote_group(request, *size)
            .await
            .expect("a quote");
        let most = quote.most.expect("known");
        for server in started(&rig, &kind).await {
            let end = at("2026-01-01T14:34:00Z");
            assert_eq!((server.reserved_end, server.proved_end), (end, Some(end)));
        }
        end_all(&rig).await;

        // Half a minute later the last full minute is a later one. What the person saw covers that.
        rig.fake.pass_time(SignedDuration::from_secs(20));
        let request = Request {
            max_usd: Some(most),
            ..request.clone()
        };
        for server in started(&rig, &(request, *size)).await {
            assert_eq!(server.reserved_end, at("2026-01-01T14:35:00Z"));
        }
        end_all(&rig).await;
    }
}

#[tokio::test]
async fn an_end_that_would_move_too_late_is_refused_before_money_is_set_aside() {
    let rig = rig(HeldEnds::DAILY);
    let [alone, ..] = kinds(minutes(120));
    let id = rig.start(&alone.0).await;
    let old = rig.server(&id).proved_end.expect("an end");
    let spent = rig.spent();
    rig.fake.pass_time(minutes(90));
    let late = rig.life().quote_extension(&id, old + minutes(60));
    let late = late.expect_err("too late");
    assert_eq!(late.cause, Cause::Unsupported);
    assert!(
        late.message.contains("only until 35m before it"),
        "{late:?}"
    );
    let extend = rig.life().extend(&id, old + minutes(60)).await;
    assert_eq!(extend.expect_err("too late"), late);
    assert_eq!((rig.spent(), rig.server(&id).reserved_end), (spent, old));
    end_all(&rig).await;
}

/// What was written down as spent for the server with this name.
fn spent_on(rig: &Rig, name: &str) -> Usd {
    let records = rig.records();
    let its = |record: &&Record| record.name == name && record.server().is_some();
    let id = &records.iter().find(its).expect("a server").id;
    let spent = records.iter().find_map(|record| match &record.body {
        Body::Reservation(money) if money.server == *id => money.spent,
        _ => None,
    });
    spent.expect("it is closed")
}

/// What was spent on each of three, the least first. Which of them ran into trouble is not known before, because all
/// of them are asked for at once.
fn costs(rig: &Rig) -> Vec<Usd> {
    let mut all: Vec<_> = (1..=3)
        .map(|number| spent_on(rig, &format!("trial-{number}")))
        .collect();
    all.sort();
    all
}

#[tokio::test]
async fn one_of_a_group_that_ran_and_was_taken_back_counts_and_its_group_goes_on() {
    let rig = Rig::new();
    let taken = Trouble::TakenBack { minutes: 2 };
    rig.fake.make_trouble(Operation::Start, taken);
    let two_will_do = Size {
        at_least: 2,
        ..THREE
    };
    let stop = Stop::default();
    let (life, request) = (rig.life(), request());
    let group = life.start_group(&request, Some(two_will_do), &stop).await;
    let group = group.expect("two are enough");
    assert_eq!((group.servers.len(), group.failed.len()), (2, 1));
    let failed = &group.failed[0];
    assert_eq!(failed.why.cause, Cause::NoCapacity);
    let server = rig.server(&failed.id);
    assert_eq!(
        (server.state, server.provider_id),
        (ServerState::Gone, None)
    );
    assert!(server.started_at.is_some(), "it did run");
    // An hour at least counts, as for every server.
    assert_eq!(spent_on(&rig, &failed.name), server.price_per_hour);
    end_all(&rig).await;
}

#[tokio::test]
async fn in_a_group_that_is_given_up_each_server_counts_for_itself() {
    let rig = Rig::new();
    rig.fake
        .make_trouble(Operation::Start, Trouble::TakenBack { minutes: 90 });
    rig.fake.make_trouble(Operation::Start, Trouble::QuotaFull);
    let stop = Stop::default();
    let group = rig.life().start_group(&request(), Some(THREE), &stop).await;
    let why = group.expect_err("too few");
    assert!(why.message.contains("nothing of them is left"), "{why:?}");
    // How many were asked for before all of them were told to stop is a matter of the moment.
    let costs = costs(&rig);
    let ran = costs.iter().filter(|cost| **cost > Usd::ZERO).count();
    assert_eq!(ran, rig.fake.starts(), "{costs:?}");
    assert_eq!(costs[0], Usd::ZERO, "the one that was refused never ran");
    let hour_and_a_half = anyrig_fake::PRICE.per_hour_for(minutes(90));
    assert_eq!(costs.last().copied(), hour_and_a_half, "{costs:?}");
    // This checks too that no less was written down than was billed.
    rig.assert_settled();
}

/// One alone, and all of a group: what stays is in none of the numbers but its own.
#[tokio::test]
async fn what_stays_after_the_end_goes_into_every_record_with_its_price() {
    for kind in kinds(minutes(240)) {
        let rig = Rig::new();
        rig.fake.let_disks_stay();
        rig.fake.tell_what_stays();
        let all = started(&rig, &kind).await;
        for server in &all {
            assert_eq!(server.after_end_per_hour, Some(anyrig_fake::DISK_PRICE));
        }
        rig.fake.pass_time(SignedDuration::from_hours(4 + 30));
        let outcomes = rig.recover().await;
        assert_eq!(outcomes, vec![Outcome::Ended; all.len()]);
        rig.assert_settled();
        // Thirty hours of a disk, and not of a server.
        let count = i32::try_from(all.len()).expect("few");
        let most = anyrig_fake::PRICE.per_hour_for(SignedDuration::from_hours(6) * count);
        assert!(Some(rig.spent()) < most, "{} was written down", rig.spent());
    }
}

/// The second question of a look is as patient as the first.
#[tokio::test]
async fn a_look_at_what_may_have_stayed_waits_no_longer_than_any_other() {
    let rig = Rig::new();
    rig.fake.let_disks_stay();
    let id = rig.start(&request()).await;
    rig.fake
        .make_trouble(Operation::Look, Trouble::NeverAnswers);
    let look = Look {
        answer: Duration::from_millis(1500),
        without: &[],
    };
    let outcomes = rig.recover_within(look);
    let outcomes = tokio::time::timeout(Duration::from_secs(20), outcomes).await;
    let outcomes = outcomes.expect("it gives up");
    assert!(
        matches!(outcomes.as_slice(), [Outcome::NoAnswer(_)]),
        "{outcomes:?}"
    );
    rig.life().end(&id).await.expect("ended");
    rig.assert_settled();
}
