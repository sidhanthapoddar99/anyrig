//! The cases that the rule was agreed by, all in one world. The accounts are invented, because the rule names
//! no provider.

use anyrig_types::{
    cause::{Cause, Refusal},
    server::{Capacity, Sends},
    specs::{Arch, Gpus, Specs},
};
use jiff::Timestamp;

use super::*;
use crate::choosing::{
    Allowed, By, Closed, Named, Paid, Place, Quota, Room, Source, none_fits, says,
};

const START: &str = "2027-01-10T12:00:00Z";

fn time(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

const fn cents(cents: u64) -> Usd {
    Usd::from_micros(cents * 10_000)
}

struct Machine {
    account: &'static str,
    name: &'static str,
    cpus: u32,
    cards: u32,
    set_aside: u64,
    /// In thousandths of a dollar for a GiB.
    traffic: Option<u64>,
}

fn rented(one: &Machine) -> Candidate {
    Candidate {
        place: Place {
            account: one.account.to_owned(),
            provider: format!("{}-cloud", one.account),
            region: "here".to_owned(),
            server_type: one.name.to_owned(),
            capacity: Capacity::OnDemand,
        },
        specs: specs(one.cpus, one.cards),
        price_per_hour: Some(cents(one.set_aside)),
        now_per_hour: None,
        least: None,
        traffic_out_per_gib: one.traffic.map(|its| Usd::from_micros(its * 1000)),
        after_end_per_hour: None,
        host: None,
        until: (one.cards > 0).then(|| time("2027-02-09T00:00:00Z")),
        most_servers: None,
        paid: None,
        quota: None,
        is_session: false,
        distance_km: None,
        gives_notice: true,
        is_home_region: true,
        barred: None,
    }
}

fn specs(cpus: u32, cards: u32) -> Specs {
    let gpus = if cards == 0 {
        Gpus::NONE
    } else {
        Gpus {
            count: cards,
            model: Some("RTX 4090".to_owned()),
            memory_mib: Some(24 * 1024),
        }
    };
    Specs {
        cpus: Some(cpus),
        memory_mib: Some(u64::from(cpus) * 4 * 1024),
        gpus: Some(gpus),
        arch: Some(Arch::X86),
    }
}

fn machine(
    account: &'static str,
    name: &'static str,
    (cpus, cards): (u32, u32),
    set_aside: u64,
    traffic: u64,
) -> Candidate {
    rented(&Machine {
        account,
        name,
        cpus,
        cards,
        set_aside,
        traffic: Some(traffic),
    })
}

fn credit(account: &str, dollars: u64, last_day: &str) -> Credit {
    Credit {
        account: account.to_owned(),
        id: format!("credit of {account}"),
        left: cents(dollars * 100),
        expires: time(&format!("{last_day}T00:00:00Z")),
    }
}

/// The one world that every case begins with.
fn world() -> World {
    let mut spot = machine("amber", "a8", (8, 0), 40, 90);
    spot.now_per_hour = Some(cents(15));
    spot.place.capacity = Capacity::Spot;
    let room = |account: &str| {
        let room = Room {
            cap: "the cap of the day".to_owned(),
            left: cents(100_000),
        };
        (account.to_owned(), room)
    };
    World {
        candidates: vec![
            machine("amber", "a8", (8, 0), 40, 90),
            spot,
            machine("birch", "b8", (8, 0), 30, 120),
            machine("cedar", "c8", (8, 0), 45, 87),
            machine("dune", "d8", (8, 1), 35, 0),
            machine("dune", "d16", (16, 2), 80, 0),
        ],
        credits: vec![
            credit("birch", 50, "2027-01-31"),
            credit("cedar", 100, "2027-01-20"),
        ],
        rooms: ["amber", "birch", "cedar", "dune"].map(room).into(),
        closed: Vec::new(),
    }
}

fn job() -> Job {
    Job {
        need: "cpus=8,mem=32G".parse().expect("a need"),
        server_type: None,
        account: None,
        capacity: Allowed::Only(Capacity::OnDemand),
        is_near: false,
        start: time(START),
        end: time(START) + SignedDuration::from_hours(4),
        servers: 1,
        at_least: 1,
        traffic_out_gib: None,
        sends: Vec::new(),
        from: None,
    }
}

/// The first machine with this name.
fn named<'a>(world: &'a mut World, name: &str) -> &'a mut Candidate {
    let mut all = world.candidates.iter_mut();
    all.find(|one| one.place.server_type == name)
        .expect("a machine")
}

fn no_credit(world: &mut World) {
    world.credits.clear();
}

type Change = fn(&mut World, &mut Job);

/// Its number, what is different, and the sentence that has to come out.
const CASES: &[(u8, Change, &str)] = &[
    (
        3,
        |_, _| {},
        "c8 in cedar for $1.80, because its credit expires first, on 2027-01-20; next best is b8 in birch for \
         $1.20 from a credit.",
    ),
    (
        4,
        |world, _| {
            world.credits[1].left = cents(150);
        },
        "b8 in birch for $1.20, because its credit covers the job and expires on 2027-01-31; next best is d8 in \
         dune for $1.40.",
    ),
    (
        5,
        |world, _| no_credit(world),
        "b8 in birch for $1.20, because it is the cheapest that fits; next best is d8 in dune for $1.40.",
    ),
    (
        6,
        |world, job| {
            no_credit(world);
            job.traffic_out_gib = Some(100);
        },
        "d8 in dune for $1.40, because it is the cheapest that fits, with 100 GiB sent out; next best is d16 in \
         dune for $3.20.",
    ),
    (
        7,
        |world, _| {
            for name in ["c8", "d8", "d16"] {
                named(world, name).barred = Some(Out::ProjectForbids);
            }
        },
        "b8 in birch for $1.20, because its credit covers the job and expires on 2027-01-31; next best is a8 in \
         amber for $1.60.",
    ),
    (
        9,
        |world, job| {
            no_credit(world);
            job.capacity = Allowed::Any;
        },
        "a8 in amber as Spot for about $0.60, because it is the cheapest that fits; next best is b8 in birch for \
         $1.20. As Spot an hour costs $0.15/h now, and it can rise to $0.40/h, the price on demand. So $1.60 is set \
         aside. amber-cloud may take it back at any time and announces that shortly before.",
    ),
    (
        10,
        |world, job| {
            let need = "cpus=8,mem=32G,gpu=1,gpu-model=RTX 4090,gpu-mem=24G";
            job.need = need.parse().expect("a need");
            named(world, "d8").until = Some(job.start + SignedDuration::from_hours(2));
        },
        "d16 in dune for $3.20, because it is the only one that fits.",
    ),
    (
        11,
        |world, _| {
            world.credits[1].expires = time("2027-01-10T23:59:00Z");
        },
        "b8 in birch for $1.20, because its credit covers the job and expires on 2027-01-31; next best is d8 in \
         dune for $1.40.",
    ),
    (
        12,
        |world, _| {
            no_credit(world);
            named(world, "a8").price_per_hour = Some(cents(30));
        },
        "a8 in amber for $1.20, because it is the cheapest that fits; next best is b8 in birch for $1.20.",
    ),
    (
        13,
        |_, job| {
            job.account = Some(Named {
                account: "amber".to_owned(),
                by: By::Request,
            });
        },
        "a8 in amber for $1.60, because you named the account; without --account it would be c8 in cedar for \
         $1.80 from a credit.",
    ),
    (
        14,
        |world, _| {
            let mut unknown = machine("amber", "a0", (8, 0), 5, 90);
            unknown.specs.memory_mib = None;
            world.candidates.push(unknown);
        },
        "c8 in cedar for $1.80, because its credit expires first, on 2027-01-20; next best is b8 in birch for \
         $1.20 from a credit.",
    ),
];

#[test]
fn every_agreed_case_gives_its_machine_its_cost_its_reason_and_the_next_best() {
    for (number, change, sentence) in CASES {
        let (mut world, mut job) = (world(), job());
        change(&mut world, &mut job);
        // The same answer whatever the order is that the providers came in.
        for turn in 0..50 {
            let at = turn % world.candidates.len();
            world.candidates.rotate_left(at);
            if turn % 2 == 1 {
                world.candidates.reverse();
            }
            world.credits.reverse();
            let choice =
                choose(&job, &world).unwrap_or_else(|none| panic!("case {number}: {none:?}"));
            assert_eq!(
                says(&choice, &job, &world),
                *sentence,
                "case {number}, turn {turn}"
            );
            let is_out = |pick: &Pick| {
                let mut out = choice.left_out.iter();
                out.any(|one| one.candidate == pick.candidate)
            };
            assert!(!is_out(&choice.chosen), "case {number}");
            assert!(!choice.next.as_ref().is_some_and(is_out), "case {number}");
        }
    }
}

/// Case 8: a cap that has no room refuses, however low the price is and whoever pays it.
#[test]
fn a_cap_without_room_leaves_nothing_and_says_which_one_came_closest() {
    let mut world = world();
    for room in world.rooms.values_mut() {
        room.left = cents(100);
    }
    let job = job();
    let none = choose(&job, &world).expect_err("nothing fits under the cap");
    let refusal = none_fits(&none, &job, &world);
    assert_eq!(refusal.cause, Cause::CapReached);
    assert_eq!(
        refusal.message,
        "No machine fits, because the cheapest one, b8 in birch, costs $1.20 and the cap of the day has $1.00 left"
    );
    // Without any cap nothing starts either.
    world.rooms.clear();
    let none = choose(&job, &world).expect_err("nothing starts without a cap");
    assert_eq!(none_fits(&none, &job, &world).cause, Cause::NoCap);
}

/// The highest amount meets the cap, and not the lower one that is expected.
#[test]
fn a_spot_price_meets_a_cap_with_what_is_set_aside_for_it() {
    let mut world = world();
    no_credit(&mut world);
    let mut job = job();
    job.capacity = Allowed::Only(Capacity::Spot);
    let spot = choose(&job, &world).expect("a Spot server").chosen;
    let costs = (spot.costs.expected, spot.costs.most);
    assert_eq!(costs, (Some(cents(60)), cents(160)));
    for room in world.rooms.values_mut() {
        room.left = cents(159);
    }
    choose(&job, &world).expect_err("the cap holds what is set aside");
}

/// The Spot server of the world, which costs less than every other machine.
fn spot(world: &mut World) -> &mut Candidate {
    let mut all = world.candidates.iter_mut();
    all.find(|one| one.is_spot()).expect("a Spot server")
}

/// A person who takes a Spot server hears both prices, and that it can go without a word.
#[test]
fn a_provider_that_gives_no_warning_is_named() {
    let mut world = world();
    no_credit(&mut world);
    spot(&mut world).gives_notice = false;
    let mut job = job();
    job.capacity = Allowed::Only(Capacity::Spot);
    let choice = choose(&job, &world).expect("a Spot server");
    assert!(!choice.falls_back, "nobody allowed one on demand");
    let text = says(&choice, &job, &world);
    for part in [
        "costs $0.15/h now",
        "can rise to $0.40/h, the price on demand",
        "$1.60 is set aside",
        "amber-cloud may take it back at any time and gives no warning before it.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("takes its place"), "{text}");
}

/// Its price on demand is the most that it can cost, and no reason to call it cheap.
#[test]
fn a_spot_price_that_nobody_knows_never_wins() {
    let mut world = world();
    no_credit(&mut world);
    // Even its highest price would be the lowest one here.
    let its = spot(&mut world);
    (its.now_per_hour, its.price_per_hour) = (None, Some(cents(20)));
    let mut job = job();
    job.capacity = Allowed::Any;
    let choice = choose(&job, &world).expect("one with a price");
    assert_eq!(choice.chosen.candidate.place.server_type, "b8");
    // A credit does not make it known.
    world.credits = vec![credit("amber", 50, "2027-01-12")];
    let choice = choose(&job, &world).expect("one with a price");
    assert!(!choice.chosen.candidate.is_spot());
    // Alone it is still to be had, and the sentence says what is missing.
    job.capacity = Allowed::Only(Capacity::Spot);
    let choice = choose(&job, &world).expect("the only one");
    let text = says(&choice, &job, &world);
    assert!(
        text.contains("at most $0.80, because nobody knows its Spot price now")
            && text.contains("Nobody knows what an hour costs as Spot now"),
        "{text}"
    );
}

/// A start can only turn to the same machine, so the person hears of it only when that is the best one on demand.
#[test]
fn a_spot_server_turns_to_the_same_one_on_demand_when_that_is_the_next_best() {
    let mut world = world();
    no_credit(&mut world);
    let mut job = job();
    job.capacity = Allowed::Any;
    assert!(!choose(&job, &world).expect("a Spot server").falls_back);
    for name in ["b8", "d8"] {
        named(&mut world, name).barred = Some(Out::ProjectForbids);
    }
    let choice = choose(&job, &world).expect("a Spot server");
    assert!(choice.falls_back);
    let text = says(&choice, &job, &world);
    assert!(
        text.contains("the same one on demand takes its place"),
        "{text}"
    );
}

/// A price of the moment above the one on demand is never paid, because the start is bound to that one.
#[test]
fn a_spot_server_never_counts_more_than_on_demand() {
    let mut world = world();
    no_credit(&mut world);
    spot(&mut world).now_per_hour = Some(cents(90));
    let mut job = job();
    job.capacity = Allowed::Only(Capacity::Spot);
    let costs = choose(&job, &world).expect("a Spot server").chosen.costs;
    assert_eq!((costs.expected, costs.most), (Some(cents(160)), cents(160)));
}

/// What the saves of a job send is in the number that is compared and in the one that meets the caps. In the bucket's
/// own region they send for nothing.
#[test]
fn the_traffic_of_saves_is_compared_and_meets_the_caps() {
    let mut world = world();
    no_credit(&mut world);
    let mut job = job();
    job.sends = vec![Sends {
        provider: "amber-cloud".to_owned(),
        region: "here".to_owned(),
        bytes: 100 << 30,
    }];
    let choice = choose(&job, &world).expect("one that sends for nothing");
    assert_eq!(choice.chosen.candidate.place.server_type, "d8");
    named(&mut world, "d8").barred = Some(Out::ProjectForbids);
    let choice = choose(&job, &world).expect("the one beside its bucket");
    let text = says(&choice, &job, &world);
    assert!(
        text.starts_with("a8 in amber for $1.60, because")
            && text.contains("with the traffic of its saves"),
        "{text}"
    );
    named(&mut world, "a8").barred = Some(Out::ProjectForbids);
    named(&mut world, "d16").barred = Some(Out::ProjectForbids);
    let choice = choose(&job, &world).expect("one that pays for its saves");
    let costs = choice.chosen.costs;
    assert_eq!(
        (costs.expected, costs.most),
        (Some(cents(1050)), cents(1050))
    );
    for room in world.rooms.values_mut() {
        room.left = cents(1049);
    }
    choose(&job, &world).expect_err("the cap counts what the saves send");
}

/// It would bill on after it was taken back, and nobody would end it.
#[test]
fn a_spot_server_that_only_pauses_needs_the_background_service() {
    let mut world = world();
    spot(&mut world).barred = Some(Out::NeedsService);
    let mut job = job();
    job.capacity = Allowed::Only(Capacity::Spot);
    let none = choose(&job, &world).expect_err("nobody would end it");
    let refusal = none_fits(&none, &job, &world);
    assert!(refusal.fix.contains("anyrig service start"), "{refusal:?}");
}

#[test]
fn traffic_without_a_price_is_never_free() {
    let mut world = world();
    named(&mut world, "c8").traffic_out_per_gib = None;
    let mut job = job();
    job.traffic_out_gib = Some(100);
    let choice = choose(&job, &world).expect("another one");
    // Its credit would come first, and nobody can say that the credit covers it.
    let paid = choice.chosen.paid_by.expect("a credit").account;
    assert_eq!(paid, "birch");
}

/// A person hears of a stranger, and of what still bills later, in the sentence that is kept beside the server.
#[test]
fn whose_machine_it_is_and_what_its_end_leaves_stand_in_the_reason() {
    let mut world = world();
    no_credit(&mut world);
    let its = named(&mut world, "b8");
    its.host = Some("a stranger's machine, verified".to_owned());
    its.after_end_per_hour = Some(cents(1));
    let job = job();
    let choice = choose(&job, &world).expect("the cheapest");
    let text = says(&choice, &job, &world);
    assert!(
        text.ends_with(
            ". Whose machine it is: a stranger's machine, verified. After its own end it costs $0.01/h until \
             anyrig deletes it."
        ),
        "{text}"
    );
}

/// An account that is closed answers with its own cause, and of several the one that is the closest to a start.
#[test]
fn a_closed_account_says_its_own_cause() {
    let closed = |account: &str, out, cause| Closed {
        account: account.to_owned(),
        out,
        why: Refusal::new(
            cause,
            format!("{account} is closed."),
            format!("Open {account}"),
        ),
    };
    let world = World {
        closed: vec![
            closed("amber", Out::RegionOff, Cause::WrongRegion),
            closed("birch", Out::TooOld, Cause::LoginExpired),
        ],
        ..World::default()
    };
    let job = job();
    let none = choose(&job, &world).expect_err("nobody was asked");
    let refusal = none_fits(&none, &job, &world);
    assert_eq!(refusal.cause, Cause::LoginExpired);
    assert_eq!(refusal.message, "No machine fits, because birch is closed");
    assert_eq!(refusal.fix, "Open birch");
}

/// What the account pays for already goes before a credit and before a lower price, because it adds nothing. The caps
/// still see all of it.
#[test]
fn a_free_place_that_is_paid_for_goes_first_and_the_caps_count_its_whole_price() {
    let mut world = world();
    named(&mut world, "a8").paid = Some(Paid {
        kind: "capacity reservation".to_owned(),
        id: "r-1".to_owned(),
        places: 1,
    });
    let mut job = job();
    let choice = choose(&job, &world).expect("the free place");
    let costs = choice.chosen.costs;
    assert_eq!((costs.expected, costs.most), (Some(Usd::ZERO), cents(160)));
    assert_eq!(
        says(&choice, &job, &world),
        "a8 in amber for $0.00 more, because it has a free place in your capacity reservation r-1, which you pay for \
         already, so it goes before c8 in cedar for $1.80 from a credit. The caps still count its full price, $1.60."
    );
    // What it sends is on no reservation.
    job.traffic_out_gib = Some(100);
    let choice = choose(&job, &world).expect("the free place");
    assert_eq!(choice.chosen.costs.expected, Some(cents(900)));
    job.traffic_out_gib = None;
    // A place for one of two is not free of charge for both.
    (job.servers, job.at_least) = (2, 2);
    assert_ne!(choose(&job, &world).expect("two").why, Why::PaidAlready);
    (job.servers, job.at_least) = (1, 1);
    for room in world.rooms.values_mut() {
        room.left = cents(159);
    }
    let choice = choose(&job, &world).expect("another one");
    assert_ne!(choice.why, Why::PaidAlready);
}

/// A zero would win every time, so a price that nobody knows is no number at all.
#[test]
fn a_price_that_nobody_knows_is_never_chosen_and_never_forgotten() {
    let mut world = world();
    no_credit(&mut world);
    named(&mut world, "a8").price_per_hour = None;
    let mut job = job();
    let choice = choose(&job, &world).expect("another one");
    let text = says(&choice, &job, &world);
    assert!(text.starts_with("b8 in birch for $1.20"), "{text}");
    assert!(
        text.contains("of those with a price")
            && text.ends_with("Not compared: amber has types whose price in dollars nobody knows."),
        "{text}"
    );
    // It stands last where the cheapest come first.
    job.server_type = Some("a8".to_owned());
    let none = choose(&job, &world).expect_err("nothing with a price");
    let refusal = none_fits(&none, &job, &world);
    assert_eq!(refusal.cause, Cause::CannotTell, "{refusal:?}");
}

/// An answer that is missing makes the choice smaller, and the sentence that is kept beside the server says so.
#[test]
fn who_was_not_compared_stands_in_the_reason() {
    let mut world = world();
    no_credit(&mut world);
    let closed = |account: &str, out| Closed {
        account: account.to_owned(),
        out,
        why: Refusal::new(Cause::Unreachable, "It is closed", "Open it"),
    };
    world.closed = vec![
        closed("elm", Out::NoAnswer),
        // Two of its regions gave no answer.
        closed("elm", Out::NoAnswer),
        closed("fir", Out::Strangers),
        closed("gum", Out::Session),
        closed("hazel", Out::ProjectForbids),
    ];
    let job = job();
    let choice = choose(&job, &world).expect("the cheapest");
    let text = says(&choice, &job, &world);
    for part in [
        "because it is the cheapest that fits of those with a price",
        "Not compared: elm gave no new answer; fir has the machines of strangers, and only --account fir or",
        "; gum gives sessions and no servers, and only --account gum allows them.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("hazel"), "{text}");
}

/// The least that a start costs, the count of servers and the traffic of each are all in the one number.
#[test]
fn everything_that_a_start_costs_is_in_the_number_that_is_compared() {
    let mut world = world();
    no_credit(&mut world);
    // The cheapest by the hour asks for five dollars, however short it runs.
    named(&mut world, "b8").least = Some(cents(500));
    let mut job = job();
    let choice = choose(&job, &world).expect("another one");
    assert_eq!(choice.chosen.candidate.place.server_type, "d8");
    let last = |choice: &Choice| choice.next.clone().expect("one more").candidate.place;
    assert_eq!(last(&choice).server_type, "a8");

    (job.servers, job.at_least) = (3, 3);
    job.traffic_out_gib = Some(10);
    let choice = choose(&job, &world).expect("three");
    assert_eq!(choice.chosen.costs.most, cents(3 * 140));
    let text = says(&choice, &job, &world);
    assert!(text.starts_with("3 × d8 in dune for $4.20"), "{text}");
    let next = choice.next.expect("one more").costs.most;
    assert_eq!(next, cents(3 * (160 + 90)));
}

#[test]
fn a_full_quota_and_a_single_machine_leave_a_type_out() {
    let mut world = world();
    no_credit(&mut world);
    named(&mut world, "b8").quota = Some(Quota {
        name: "vCPUs".to_owned(),
        fits: 1,
    });
    named(&mut world, "d8").most_servers = Some(1);
    let mut job = job();
    (job.servers, job.at_least) = (2, 2);
    let choice = choose(&job, &world).expect("another one");
    assert_eq!(choice.chosen.candidate.place.server_type, "a8");
    let outs: Vec<_> = choice.left_out.iter().map(|one| one.out.word()).collect();
    assert_eq!(outs, ["quota-full", "only-so-many"]);
    // When nothing else is left, the person hears of the quota.
    job.server_type = Some("b8".to_owned());
    let none = choose(&job, &world).expect_err("no room");
    let refusal = none_fits(&none, &job, &world);
    assert_eq!(refusal.cause, Cause::QuotaFull);
    assert!(
        refusal
            .message
            .contains("\"vCPUs\" has room for 1 of the 2 servers"),
        "{refusal:?}"
    );
}

/// A session is taken only by its name, and the person hears what it is not.
#[test]
fn a_session_says_that_it_is_no_server() {
    let mut world = world();
    named(&mut world, "a8").is_session = true;
    let mut job = job();
    job.account = Some(Named {
        account: "amber".to_owned(),
        by: By::Request,
    });
    let choice = choose(&job, &world).expect("the named one");
    let text = says(&choice, &job, &world);
    assert!(
        text.contains("nobody can log in with ssh, and the provider may take it away"),
        "{text}"
    );
}

/// An image lies in one account. The others stay out for that reason, and a machine without room for its disk too.
#[test]
fn a_job_from_an_image_runs_only_where_the_image_lies() {
    let mut world = world();
    let mut job = job();
    job.from = Some(Source {
        called: "image tools".to_owned(),
        owner: "account birch".to_owned(),
        region: "here".to_owned(),
        arch: Some(Arch::X86),
        disk_gib: Some(108),
    });
    world.candidates.retain(|one| one.place.account == "birch");
    let away = |account: &str| Closed {
        account: account.to_owned(),
        out: Out::ImageElsewhere,
        why: Refusal::new(
            Cause::NoImage,
            "image tools lies in account birch",
            "Name it",
        ),
    };
    world.closed = ["amber", "cedar"].map(away).into();
    let choice = choose(&job, &world).expect("one is left");
    assert_eq!(
        says(&choice, &job, &world),
        "b8 in birch for $1.20, because its credit covers the job and expires on 2027-01-31. It starts from image tools, which lies only in \
         account birch, here. Left out for that: amber, cedar."
    );
    named(&mut world, "b8").barred = Some(Out::NoSuchDisk(108));
    let none = choose(&job, &world).expect_err("nothing has such a disk");
    let why = none_fits(&none, &job, &world);
    assert!(why.message.contains("108 GiB"), "{why:?}");
    // On another processor the image does not start.
    let b8 = named(&mut world, "b8");
    (b8.barred, b8.specs.arch) = (None, Some(Arch::Arm));
    choose(&job, &world).expect_err("another processor");
}
