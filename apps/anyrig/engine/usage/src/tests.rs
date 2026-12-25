//! What holds over all of it: what a server costs while it does nothing, what stays once the looks are gone, and that
//! nothing here says more than somebody saw.

use anyrig_fake::Operation;
use anyrig_store::{BucketCopy, Sent};
use anyrig_types::{
    id::RecordId,
    record::Body,
    units::{OwnPrice, Rate},
};
use jiff::SignedDuration;

use crate::{
    Asked, ask,
    testing::{HOUR, PROVIDERS, Rig},
    thin,
    view::Is,
};

const DAY: SignedDuration = SignedDuration::from_hours(24);
const OWN: &str = "[servers.homelab]\nssh = \"me@homelab\"\nusd_per_hour = 1000\n";

fn all() -> Asked {
    Asked::default()
}

fn one(id: &RecordId) -> Asked {
    Asked {
        server: Some(id.clone()),
        idle: false,
    }
}

/// Everything that was seen of a server is the same before and after its looks and its samples go.
#[test]
fn what_is_old_goes_and_its_hours_and_sums_stay_as_they_were() {
    let rig = Rig::new("");
    let server = rig.server("demo", "2", |_| {});
    rig.seen(&server, HOUR * 2, 500);
    let looked = rig.ran(&server, HOUR);
    rig.seen(&server, HOUR * 3, 0);
    rig.passes(HOUR);
    let sampled = rig.ran_sampled(&server, SignedDuration::from_mins(10), (100, 4 << 30));
    let end = rig.now();
    let sum = |id| crate::runs::used(&rig.store, id).expect("read");
    let sums = (sum(&looked), sum(&sampled));
    assert!(sums.0.is_some() && sums.1.is_some(), "{sums:?}");
    let idle = rig.servers(&one(&server)).servers.remove(0).idle_in_all;
    let idle = idle.expect("asked for");
    assert_eq!(idle.seconds, 3 * 3600);
    assert_eq!(idle.cost_words.as_deref(), Some("$6.00"));

    let from = jiff::Timestamp::UNIX_EPOCH;
    let left = || {
        let looks = rig.store.looks(&server, from).expect("read").len();
        (looks, rig.store.samples(&sampled).expect("read").len())
    };
    let hours = || rig.store.use_hours(&server, from).expect("read");
    let (first, tidies) = (left(), |rig: &Rig| {
        thin::when_due(&rig.store, HOUR, rig.now()).expect("tidied");
    });
    let mut kept = Vec::new();
    for days in [2, 29, 31, 40, 400] {
        rig.passes((end + DAY * days).duration_since(rig.now()));
        tidies(&rig);
        if kept.is_empty() {
            kept = hours();
            assert!(kept.len() >= 6, "{kept:?}");
        }
        assert_eq!(left(), if days < 30 { first } else { (0, 0) }, "{days}");
        assert_eq!(hours(), kept, "{days}");
        assert_eq!((sum(&looked), sum(&sampled)), sums, "{days}");
        let its = rig.servers(&one(&server)).servers.remove(0);
        assert_eq!(its.idle_in_all.as_ref(), Some(&idle), "{days}");
    }
    let Body::Run(run) = rig.record(&sampled).body else {
        panic!("a run");
    };
    assert_eq!(run.sampled, None, "so nobody looks for them");
}

/// A home that only the command line uses has nobody who sums a run up, and the looks at it go all the same.
#[test]
fn a_run_is_summed_up_before_the_looks_at_it_go() {
    let rig = Rig::new("");
    let server = rig.server("demo", "2", |_| {});
    rig.seen(&server, HOUR, 500);
    let run = rig.ran(&server, HOUR);
    let sum = || crate::runs::used(&rig.store, &run).expect("read");
    let before = sum().expect("seen");
    assert_eq!(before.seconds_seen, 3600);
    rig.passes(DAY * 31);
    thin::when_due(&rig.store, HOUR, rig.now()).expect("tidied");
    assert_eq!(sum(), Some(before));
}

#[test]
fn only_what_is_rented_counts_as_money_and_units_never_count_as_dollars() {
    let rig = Rig::new(OWN);
    let demo = rig.server("demo", "2", |_| {});
    let units = |thousandths_per_hour| OwnPrice {
        unit: "compute units".to_owned(),
        thousandths_per_hour,
        rate: Some(Rate {
            each: anyrig_types::money::Usd::from_micros(100_000),
            from: "a test".to_owned(),
            as_of: None,
        }),
    };
    let paid = rig.server("paid", "0.17", |server| {
        server.own_price = Some(units(1700).into())
    });
    let linked = rig.server("linked", "0.5", |server| {
        (server.is_linked, server.own_price) = (true, Some(units(5000).into()));
    });
    let busy = rig.server("busy", "4", |_| {});
    let own = rig.own("homelab");
    let begin = rig.now();
    for (id, cpu) in [
        (&paid, 0),
        (&own, 0),
        (&linked, 0),
        (&busy, 800),
        (&demo, 0),
    ] {
        rig.passes(begin.duration_since(rig.now()));
        rig.seen(id, HOUR * 2, cpu);
    }
    let all = rig.servers(&all());
    let names: Vec<_> = all
        .servers
        .iter()
        .map(|its| (its.name.as_str(), its.stands.is))
        .collect();
    assert_eq!(
        names,
        [
            ("demo", Is::Idle),
            ("paid", Is::Idle),
            ("homelab", Is::Idle),
            ("busy", Is::Busy),
            ("linked", Is::NotKnown),
        ]
    );
    assert_eq!(all.idle_per_hour.to_string(), "$2.00");
    let its = &all.servers[1];
    assert_eq!(its.idle_cost, None, "no bare dollars");
    let words = its.idle_cost_words.as_deref().expect("units");
    assert!(words.starts_with("3.4 compute units"), "{words}");
    let together = all.idle_price.expect("two of them");
    assert!(
        together.starts_with("$2.00/h and 1.7 compute units"),
        "{together}"
    );

    let its = &all.servers[2];
    assert_eq!((&its.idle_cost, &its.idle_cost_words), (&None, &None));
    assert_eq!(its.stands.fix, None, "nothing ends it");
    let its = &all.servers[4];
    assert_eq!((its.may_be_looked_at, &its.idle_cost), (false, &None));
    let why = its.stands.why.as_deref().expect("a reason");
    assert!(
        why.contains("keep it awake") && why.contains("exec --sample"),
        "{why}"
    );

    // Nobody is told of a server that costs nothing, or of one of which nobody knows.
    let told = rig.read().notices;
    let about: Vec<_> = told.iter().map(|its| its.server.as_ref()).collect();
    assert_eq!(about, [Some(&demo), Some(&paid)]);
    assert!(told[0].message.contains("$2.00/h"), "{told:?}");
    assert!(told[1].message.contains("compute units"), "{told:?}");
}

/// What a report gets is what the page of a server shows, before and after the looks went.
#[test]
fn a_report_gets_the_same_hours_as_the_page_and_none_of_an_own_server() {
    let rig = Rig::new(OWN);
    let demo = rig.server("demo", "2", |_| {});
    let linked = rig.server("linked", "0.5", |server| server.is_linked = true);
    let own = rig.own("homelab");
    let begin = rig.now();
    rig.seen(&demo, HOUR * 3, 0);
    rig.passes(HOUR * 30);
    rig.seen(&demo, HOUR * 2, 0);
    rig.ran_sampled(&linked, SignedDuration::from_mins(10), (100, 4 << 30));
    rig.seen(&own, HOUR * 2, 0);
    let config = anyrig_config::Config::read(&rig.home.config(), &[anyrig_fake::NAME]);
    let config = config.expect("a config");
    let hours = |from| {
        let records = rig.store.list(false).expect("read");
        crate::hours_seen(&rig.store, &records, &config, from).expect("read")
    };
    let all = hours(begin);
    let idle = |id| {
        let its = all.get(id).expect("seen").iter();
        its.map(|one| u64::from(one.idle_seconds)).sum::<u64>()
    };
    let page = rig.servers(&one(&demo)).servers.remove(0).idle_in_all;
    assert_eq!(
        (idle(&demo), page.expect("asked for").seconds),
        (18_000, 18_000)
    );
    // Only the samples of its runs say anything of it, and a run is work.
    let seen: u32 = all[&linked].iter().map(|one| one.seconds_seen).sum();
    assert_eq!((seen, idle(&linked)), (600, 0));
    assert!(!all.contains_key(&own));

    // The first three hours are written down now, and what begins later is only read from there on.
    thin::when_due(&rig.store, HOUR, rig.now()).expect("tidied");
    assert_eq!(hours(begin), all);
    // The clock was set back since, so an hour that is written down has its looks still beside it.
    let write = |at| rig.store.write(|change| change.thinned(at));
    write(begin).expect("written");
    assert_eq!(hours(begin), all);
    write(rig.now()).expect("written");
    let late = hours(begin + HOUR * 20);
    let late: u32 = late[&demo].iter().map(|one| one.idle_seconds).sum();
    assert_eq!(late, 7200);
    rig.passes(DAY * 31);
    thin::when_due(&rig.store, HOUR, rig.now()).expect("tidied");
    assert_eq!(hours(begin), all);
    assert_eq!(rig.store.looks(&demo, begin).expect("read"), []);
}

/// Hours are written down up to one moment, and a quiet time goes on over it. Its short rest is idle all the same.
#[test]
fn a_quiet_time_stays_whole_where_the_written_hours_end() {
    let rig = Rig::new("");
    let server = rig.server("demo", "2", |_| {});
    let begin = rig.now();
    let quiet = HOUR * 2 + SignedDuration::from_mins(20);
    rig.seen(&server, quiet, 0);
    let idle = || {
        let its = rig.servers(&one(&server)).servers.remove(0).idle_in_all;
        its.expect("asked for").seconds
    };
    assert_eq!(idle(), 8400);
    // The first two hours are settled by then, and the third is not.
    rig.passes((begin + HOUR * 27).duration_since(rig.now()));
    thin::when_due(&rig.store, HOUR, rig.now()).expect("tidied");
    let written = rig.store.use_hours(&server, jiff::Timestamp::UNIX_EPOCH);
    assert_eq!(written.expect("read").len(), 2);
    assert_eq!(idle(), 8400);
}

/// A command whose anyrig was killed. Until somebody knows that it ended, its server is at work.
#[test]
fn a_server_is_idle_only_so_long_after_the_last_thing_that_happened_there() {
    let rig = Rig::new("");
    let server = rig.server("demo", "2", |_| {});
    let stands = || {
        let its = rig.servers(&one(&server)).servers.remove(0).stands;
        let told = rig.read().notices.len();
        assert_eq!(told, usize::from(its.is == Is::Idle), "{its:?}");
        its
    };
    let run = rig.ran(&server, SignedDuration::from_mins(1));
    let mut record = rig.record(&run);
    let Body::Run(lost) = &mut record.body else {
        panic!("a run");
    };
    (lost.ended_at, lost.exit_code, lost.ended_by) = (None, None, None);
    lost.lost_at = Some(rig.now());
    rig.changes(&record);
    rig.seen(&server, HOUR * 2, 0);
    let its = stands();
    assert_eq!(its.is, Is::NotKnown);
    assert!(its.why.expect("a reason").contains("may still run there"));

    // Somebody saw that nothing of it is left, two hours after it was lost.
    let Body::Run(lost) = &mut record.body else {
        panic!("a run");
    };
    (lost.ended_at, lost.lost_at) = (Some(rig.now()), None);
    rig.changes(&record);
    let end = rig.now();
    rig.seen(&server, SignedDuration::from_mins(59), 0);
    assert_ne!(stands().is, Is::Idle);
    rig.seen(&server, SignedDuration::from_mins(1), 0);
    let its = stands();
    assert_eq!((its.is, its.idle_since), (Is::Idle, Some(end)));
    // Nobody has looked since, so nobody can say that it still does nothing.
    rig.passes(SignedDuration::from_mins(20));
    assert_eq!(stands().is, Is::NotKnown);
}

/// It has no record of its own, and the server sends or fetches files all that time.
#[test]
fn a_copy_between_a_bucket_and_a_server_is_work_of_that_server() {
    let rig = Rig::new("");
    let server = rig.server("demo", "2", |_| {});
    let other = rig.server("other", "2", |_| {});
    rig.seen(&server, HOUR * 2, 0);
    let copy = BucketCopy {
        id: RecordId::from_parts(1, [1; 10]),
        bucket: RecordId::from_parts(1, [2; 10]),
        server: Some(server.clone()),
        from: "out".to_owned(),
        to: "one:out".to_owned(),
        files: Some(1),
        bytes: Some(1),
        adds: 0,
        sent: Sent::default(),
        is_whole: Some(true),
        started_at: rig.now() - HOUR,
        ended_at: Some(rig.now()),
    };
    let stands = |id| rig.servers(&one(id)).servers.remove(0).stands;
    assert_eq!(stands(&server).is, Is::Idle);
    let written = rig.store.write(|change| change.put_copy(&copy));
    written.expect("written");
    assert_ne!(stands(&server).is, Is::Idle);
    let idle = rig.servers(&one(&server)).servers.remove(0).idle_in_all;
    assert_eq!(idle.expect("asked for").seconds, 3600);
    // A report says the same.
    let records = rig.store.list(false).expect("read");
    let config = anyrig_config::Config::read(&rig.home.config(), &[anyrig_fake::NAME]);
    let config = config.expect("a config");
    let from = jiff::Timestamp::UNIX_EPOCH;
    let all = crate::hours_seen(&rig.store, &records, &config, from).expect("read");
    let idle = all[&server].iter().map(|one| u64::from(one.idle_seconds));
    assert_eq!(idle.sum::<u64>(), 3600);
    assert_ne!(stands(&other).is, Is::Busy);
}

#[test]
fn the_advice_names_the_cheapest_type_that_its_provider_sells_today() {
    let rig = Rig::new("");
    rig.fake.rent_more_types();
    let server = rig.server("demo", "1.80", |_| {});
    // Three cores of 32, and 8 GiB of 64.
    let run = rig.ran_sampled(&server, HOUR, (94, 8 << 30));
    let ask = |now| ask::run(PROVIDERS, &rig.home, &run, now).expect("read");
    let used = ask(false).used.expect("seen");
    assert_eq!((used.seconds_seen, used.every_second), (3600, true));
    assert_eq!(used.memory_peak_mib, Some(8192));
    assert_eq!(
        rig.fake.calls(Operation::Offers),
        0,
        "nobody asked for prices"
    );

    let advice = ask(true).advice.expect("enough was seen");
    let better = advice.offer.expect("a type");
    // The cheapest says nothing about itself, and the others have a GPU or another processor.
    assert_eq!(better.server_type, "m7a.4xlarge");
    assert_eq!(better.price, "$1.20/h");
    let saving = advice.saving.expect("dollars");
    assert_eq!(saving.to_string(), "$0.60", "{}", advice.text);
    // It is words, and nothing else.
    for on in [
        Operation::Start,
        Operation::MoveEnd,
        Operation::End,
        Operation::Look,
    ] {
        assert_eq!(rig.fake.calls(on), 0, "{on:?}");
    }

    let own = rig.own("homelab");
    let run = rig.ran_sampled(&own, HOUR, (94, 8 << 30));
    let report = ask::run(PROVIDERS, &rig.home, &run, true).expect("read");
    assert_eq!(
        rig.fake.calls(Operation::Offers),
        1,
        "nobody sells that one"
    );
    let advice = report.advice.expect("enough was seen");
    assert_eq!((advice.offer, advice.saving), (None, None));
    assert_eq!(report.used.expect("seen").cost, None);
}
