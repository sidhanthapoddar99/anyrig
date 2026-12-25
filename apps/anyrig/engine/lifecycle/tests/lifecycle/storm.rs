//! Many programs start, extend and end servers at once for weeks. The provider's own bill then shows
//! whether the caps held. It shares no sum with anyrig, so a mistake in one does not hide in the other.
//! Some of the starts repeat a few keys, and no key may ever have two servers at once.

use std::{collections::BTreeMap, sync::Barrier, thread};

use anyrig_lifecycle::{Request, Size, Stop};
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
/// What the project file allows in a day. Half of the starts are of that project.
const PROJECT: &str = "loom";
const PROJECT_CAP: u64 = 3_500_000;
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
            wanted.project = (dice.below(2) == 0).then(|| PROJECT.to_owned());
            if dice.below(2) == 0 {
                let key = dice.below(KEYS);
                wanted.key = Some(format!("key-{key}"));
                // Mostly the same request each time, and sometimes another one.
                if dice.below(6) > 0 {
                    wanted.time = SignedDuration::from_hours(1 + key.cast_signed());
                    wanted.project = None;
                }
            } else if dice.below(3) == 0 {
                // Short enough that some of them have room together, and all of the project, whose cap is the
                // lowest.
                wanted.time = dice.time(3 * 60);
                wanted.project = Some(PROJECT.to_owned());
                return some_together(rig, &wanted, dice).await;
            }
            let started = rig.life().start(&wanted).await?;
            Ok(started.is_reused)
        }
    }
}

/// Several at once, which take all the room they want, or what is left of it when fewer will do.
async fn some_together(rig: &Rig, wanted: &Request, dice: &mut Dice) -> Result<bool, Refusal> {
    let small = |number: u64| u32::try_from(number).expect("small");
    let count = 2 + small(dice.below(3));
    let at_least = 1 + small(dice.below(count.into()));
    let size = Size { count, at_least };
    let stop = Stop::default();
    let group = rig.life().start_group(wanted, Some(size), &stop).await?;
    let got = group.servers.len();
    assert!((at_least as usize..=count as usize).contains(&got), "{got}");
    Ok(group.is_reused)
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

/// The moment, and what the provider's own bill says by then: for all servers, and for those of the project.
type Bill = (Timestamp, u64, u64);

/// The most that the bill grew within any 24 hours.
fn most_in_a_day(bills: &[Bill], of: impl Fn(&Bill) -> u64) -> u64 {
    let day = SignedDuration::from_hours(24);
    let grown = |at: usize| {
        let one = &bills[at];
        let later = bills[at..].iter();
        let same = later.take_while(|to| to.0.duration_since(one.0) <= day);
        same.map(|to| of(to) - of(one)).max()
    };
    (0..bills.len()).filter_map(grown).max().expect("some")
}

/// Counts a refusal: one for each cap, and one for a key that another request has. Any other is a mistake.
fn count(refusal: &Refusal, [day, month, project]: &mut [usize; 3], taken: &mut usize) {
    match refusal.cause {
        Cause::CapReached if refusal.message.contains("this month") => *month += 1,
        Cause::CapReached if refusal.message.contains("for project loom") => *project += 1,
        Cause::CapReached => *day += 1,
        // Two of them wanted the same server, or it ended meanwhile, or it runs that long already.
        Cause::KeyTaken => *taken += 1,
        Cause::Busy | Cause::NotFound | Cause::Usage | Cause::EndNotProved => {}
        _ => panic!("{refusal:?}"),
    }
}

#[test]
fn the_providers_own_bill_never_passes_a_cap() {
    let caps = "[caps]\nday = 9\nmonth = 60\n";
    let mut rig = Rig::with_caps(caps, "");
    rig.doors = Some(rig.fake.answer_ssh(40));
    rig.in_project("name = \"loom\"\nproviders = [\"fake\"]\ncaps.day = 3.5\n");
    let root = rig.home.root();
    let bill = |rig: &Rig| {
        let of_all = rig.fake.bill().micros();
        (rig.end_time(0), of_all, rig.fake.bill_of(PROJECT).micros())
    };
    let mut bills: Vec<Bill> = vec![bill(&rig)];
    let mut refused = [0_usize; 3];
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
            count(&refusal, &mut refused, &mut taken);
        }
        bills.push(bill(&rig));
        rig.fake.pass_time(dice.time(5 * 60));
        bills.push(bill(&rig));
    }

    let most_of_the_project = most_in_a_day(&bills, |bill| bill.2);
    let most_in_a_day = most_in_a_day(&bills, |bill| bill.1);
    let month = |at: Timestamp| {
        at.to_zoned_datetime(rig.zone.clone())
            .first_of_month()
            .map(|day| day.date())
    };
    let most_in_a_month = bills
        .iter()
        .map(|(from, before, _)| {
            let same = bills
                .iter()
                .filter(|(to, ..)| month(*to).ok() == month(*from).ok());
            same.map(|(_, bill, _)| bill.saturating_sub(*before))
                .max()
                .expect("itself")
        })
        .max()
        .expect("some");
    let records = rig.records();
    let servers = records.iter().filter_map(Record::server);
    let in_groups = servers.filter(|server| server.group.is_some()).count();
    println!(
        "{} starts, {in_groups} of them in groups, {reused} reused, {taken} keys taken, refused {refused:?}, most in a day {most_in_a_day} and {most_of_the_project} of the project, in a month {most_in_a_month}",
        rig.fake.starts()
    );
    assert!(most_in_a_day <= DAY_CAP, "{most_in_a_day} in 24 hours");
    assert!(
        most_of_the_project <= PROJECT_CAP,
        "{most_of_the_project} of the project in 24 hours"
    );
    assert!(most_in_a_month <= MONTH_CAP, "{most_in_a_month} in a month");
    // Or the caps were never near and no group was tried, and the test says nothing.
    assert!(in_groups > 2, "{in_groups}");
    assert!(refused.iter().all(|times| *times > 5), "{refused:?}");
    assert!(
        most_in_a_day > DAY_CAP / 2,
        "only {most_in_a_day} in 24 hours"
    );
    assert!(
        most_of_the_project > PROJECT_CAP / 2,
        "only {most_of_the_project} of the project in 24 hours"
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
