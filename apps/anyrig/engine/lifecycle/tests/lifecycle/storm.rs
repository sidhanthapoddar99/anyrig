//! Many programs start, extend and end servers at once for weeks. The provider's own bill then shows
//! whether the caps held. It shares no sum with anyrig, so a mistake in one does not hide in the other.
//! Some of the starts repeat a few keys, and no key may ever have two servers at once.

use std::{collections::BTreeMap, sync::Barrier, thread};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    server::ServerState,
};
use jiff::{SignedDuration, Timestamp};

use crate::rig::{Rig, request};

const THREADS: usize = 4;
const ROUNDS: usize = 120;
const DAY_CAP: u64 = 9_000_000;
const MONTH_CAP: u64 = 60_000_000;
/// So few that the same one is often asked for twice at the same moment.
const KEYS: u64 = 2;

/// The same numbers at every run, so that a failure comes back.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    fn time(&mut self, most_minutes: u64) -> SignedDuration {
        SignedDuration::from_mins(i64::try_from(1 + self.below(most_minutes)).expect("small"))
    }
}

fn running(rig: &Rig) -> Vec<RecordId> {
    let is_proved = |record: &Record| {
        let server = record.server();
        server.is_some_and(|server| server.state == ServerState::Proved)
    };
    let records = rig.records().into_iter();
    records.filter(is_proved).map(|one| one.id).collect()
}

/// One thing that a person or a program may do. True when it got a server that was there already.
async fn one_act(rig: &Rig, dice: &mut Dice) -> Result<bool, Refusal> {
    let ids = running(rig);
    let which = usize::try_from(dice.below(1 + ids.len() as u64)).expect("small");
    let time = dice.time(9 * 60);
    match (ids.get(which), dice.below(3)) {
        (Some(id), 0) => rig.life().end(id).await.map(|_| false),
        (Some(id), 1) => {
            let end = rig.end_time(0) + time;
            rig.life().extend(id, end).await.map(|_| false)
        }
        _ => {
            let mut wanted = request();
            wanted.time = time;
            if dice.below(2) == 0 {
                let key = dice.below(KEYS);
                wanted.key = Some(format!("key-{key}"));
                // Mostly the same request each time, and sometimes another one.
                if dice.below(6) > 0 {
                    wanted.time = SignedDuration::from_hours(1 + key.cast_signed());
                }
            }
            let started = rig.life().start(&wanted).await?;
            Ok(started.is_reused)
        }
    }
}

fn key_of(record: &Record) -> Option<&str> {
    let request = record.server()?.request.as_ref()?;
    Some(&request.key)
}

/// By what the provider says and not by the state in the record.
fn assert_one_for_each_key(rig: &Rig, round: usize) {
    let records = rig.records();
    let mut servers = BTreeMap::new();
    for left in rig.fake.left() {
        let its = records
            .iter()
            .find(|one| Some(&one.id) == left.tag.as_ref());
        if let Some(key) = its.and_then(key_of) {
            let other = servers.insert(key.to_owned(), left.id.clone());
            assert_eq!(other, None, "round {round}: {key} has {} too", left.id);
        }
    }
}

/// Over the whole time: the next server of a key started when the one before was gone.
fn assert_one_after_another(rig: &Rig) -> usize {
    let records = rig.records();
    let mut times: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for (key, server) in records
        .iter()
        .filter_map(|one| Some((key_of(one)?, one.server()?)))
    {
        let gone = server.gone_at.expect("all are gone");
        let started = server.started_at.expect("the provider made it");
        times.entry(key).or_default().push((started, gone));
    }
    for (key, times) in &mut times {
        times.sort();
        for pair in times.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "{key} had two at once: {pair:?}");
        }
    }
    times.values().map(Vec::len).sum()
}

#[test]
fn the_providers_own_bill_never_passes_a_cap() {
    let caps = "[caps]\nday = 9\nmonth = 60\n";
    let mut rig = Rig::with_caps(caps, "");
    rig.doors = Some(rig.fake.answer_ssh(40));
    let root = rig.home.root();
    let mut bills: Vec<(Timestamp, u64)> = vec![(rig.end_time(0), 0)];
    let mut refused = [0_usize; 2];
    let (mut reused, mut taken) = (0_usize, 0_usize);
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    for round in 0..ROUNDS {
        let (gate, seeds) = (
            Barrier::new(THREADS),
            [(); THREADS].map(|()| dice.below(u64::MAX) | 1),
        );
        let results: Vec<_> = thread::scope(|scope| {
            let all: Vec<_> = seeds
                .map(|seed| {
                    let gate = &gate;
                    scope.spawn(move || {
                        let (rig, mut dice) = (Rig::at(root), Dice(seed));
                        let runtime = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build();
                        gate.wait();
                        runtime
                            .expect("a runtime")
                            .block_on(one_act(&rig, &mut dice))
                    })
                })
                .into_iter()
                .collect();
            all.into_iter()
                .map(|one| one.join().expect("no panic"))
                .collect()
        });
        reused += results.iter().filter(|one| **one == Ok(true)).count();
        assert_one_for_each_key(&rig, round);
        for refusal in results.into_iter().filter_map(Result::err) {
            match refusal.cause {
                Cause::CapReached if refusal.message.contains("this month") => refused[1] += 1,
                Cause::CapReached => refused[0] += 1,
                // Two of them wanted the same server, or it ended meanwhile, or it runs that long already.
                Cause::KeyTaken => taken += 1,
                Cause::Busy | Cause::NotFound | Cause::Usage | Cause::EndNotProved => {}
                _ => panic!("round {round}: {refusal:?}"),
            }
        }
        bills.push((rig.end_time(0), rig.fake.bill().micros()));
        rig.fake.pass_time(dice.time(5 * 60));
        bills.push((rig.end_time(0), rig.fake.bill().micros()));
    }

    let day = SignedDuration::from_hours(24);
    let most_in_a_day = bills
        .iter()
        .enumerate()
        .flat_map(|(at, (from, before))| {
            let later = bills[at..].iter();
            later
                .take_while(move |(to, _)| to.duration_since(*from) <= day)
                .map(move |(_, bill)| bill - before)
        })
        .max()
        .expect("some");
    let month = |at: Timestamp| {
        at.to_zoned_datetime(rig.zone.clone())
            .first_of_month()
            .map(|day| day.date())
    };
    let most_in_a_month = bills
        .iter()
        .map(|(from, before)| {
            let same = bills
                .iter()
                .filter(|(to, _)| month(*to).ok() == month(*from).ok());
            same.map(|(_, bill)| bill.saturating_sub(*before))
                .max()
                .expect("itself")
        })
        .max()
        .expect("some");
    println!(
        "{} starts, {reused} reused, {taken} keys taken, refused {refused:?}, most in a day {most_in_a_day}, in a month {most_in_a_month}",
        rig.fake.starts()
    );
    assert!(most_in_a_day <= DAY_CAP, "{most_in_a_day} in 24 hours");
    assert!(most_in_a_month <= MONTH_CAP, "{most_in_a_month} in a month");
    // Or the caps were never near, and the test says nothing.
    assert!(refused.iter().all(|times| *times > 5), "{refused:?}");
    assert!(
        most_in_a_day > DAY_CAP / 2,
        "only {most_in_a_day} in 24 hours"
    );
    assert!(
        most_in_a_month > MONTH_CAP / 2,
        "only {most_in_a_month} in a month"
    );

    let wait = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    for id in running(&rig) {
        wait.block_on(rig.life().end(&id)).expect("ended");
    }
    rig.assert_settled();
    let with_keys = assert_one_after_another(&rig);
    assert!(
        with_keys > 10 && reused > 3 && taken > 0,
        "{with_keys} {reused} {taken}"
    );
    assert!(rig.spent() >= Usd::from_micros(bills.last().expect("some").1));
}
