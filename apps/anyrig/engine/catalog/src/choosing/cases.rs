//! The cases that the rule was agreed by, all in one world. The accounts are invented, because the rule names
//! no provider.

use anyrig_types::{
    cause::{Cause, Refusal},
    specs::{Arch, Gpus, Specs},
};
use jiff::Timestamp;

use super::*;
use crate::choosing::{Allowed, By, Closed, Named, Room, none_fits, says};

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
        place: Place::Rented {
            account: one.account.to_owned(),
            provider: format!("{}-cloud", one.account),
            region: "here".to_owned(),
            server_type: one.name.to_owned(),
            capacity: Capacity::OnDemand,
        },
        specs: specs(one.cpus, one.cards),
        price_per_hour: cents(one.set_aside),
        now_per_hour: None,
        least: None,
        traffic_out_per_gib: one.traffic.map(|its| Usd::from_micros(its * 1000)),
        after_end_per_hour: None,
        host: None,
        until: (one.cards > 0).then(|| time("2027-02-09T00:00:00Z")),
        distance_km: None,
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

fn own(name: &str, cpus: u32, hour: u64) -> Candidate {
    Candidate {
        place: Place::Own {
            server: name.to_owned(),
            free_cpus: Some(cpus),
        },
        specs: specs(cpus, 0),
        price_per_hour: cents(hour),
        now_per_hour: None,
        least: None,
        traffic_out_per_gib: None,
        after_end_per_hour: None,
        host: None,
        until: None,
        distance_km: None,
        is_home_region: false,
        barred: None,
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
    if let Place::Rented { capacity, .. } = &mut spot.place {
        *capacity = Capacity::Spot;
    }
    let room = |account: &str| {
        let room = Room {
            cap: "the cap of the day".to_owned(),
            left: cents(100_000),
        };
        (account.to_owned(), room)
    };
    World {
        candidates: vec![
            own("desk", 16, 0),
            own("attic", 8, 5),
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
        traffic_out_gib: None,
    }
}

/// The rented machine or own server with this name.
fn named<'a>(world: &'a mut World, name: &str) -> &'a mut Candidate {
    let is_it = |one: &&mut Candidate| match &one.place {
        Place::Own { server, .. } => server == name,
        Place::Rented { server_type, .. } => server_type == name,
    };
    world.candidates.iter_mut().find(is_it).expect("a machine")
}

fn no_own_answers(world: &mut World) {
    for name in ["desk", "attic"] {
        named(world, name).barred = Some(Out::NotReachable);
    }
}

fn no_credit(world: &mut World) {
    no_own_answers(world);
    world.credits.clear();
}

type Change = fn(&mut World, &mut Job);

/// Its number, what is different, and the sentence that has to come out.
const CASES: &[(u8, Change, &str)] = &[
    (
        1,
        |_, _| {},
        "Your own server desk for $0.00, because it has what you need and is free; next best is your own server \
         attic for $0.20.",
    ),
    (
        2,
        |world, _| named(world, "desk").barred = Some(Out::Busy),
        "Your own server attic for $0.20, because your own servers come first; next best is c8 in cedar for $1.80 \
         from a credit.",
    ),
    (
        3,
        |world, _| no_own_answers(world),
        "c8 in cedar for $1.80, because its credit expires first, on 2027-01-20; next best is b8 in birch for \
         $1.20 from a credit.",
    ),
    (
        4,
        |world, _| {
            no_own_answers(world);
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
            no_own_answers(world);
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
         $1.20.",
    ),
    (
        10,
        |world, job| {
            no_own_answers(world);
            let need = "cpus=8,mem=32G,gpu=1,gpu-model=RTX 4090,gpu-mem=24G";
            job.need = need.parse().expect("a need");
            named(world, "d8").until = Some(job.start + SignedDuration::from_hours(2));
        },
        "d16 in dune for $3.20, because it is the only one that fits.",
    ),
    (
        11,
        |world, _| {
            no_own_answers(world);
            world.credits[1].expires = time("2027-01-10T23:59:00Z");
        },
        "b8 in birch for $1.20, because its credit covers the job and expires on 2027-01-31; next best is d8 in \
         dune for $1.40.",
    ),
    (
        12,
        |world, _| {
            no_credit(world);
            named(world, "a8").price_per_hour = cents(30);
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
        "a8 in amber for $1.60, because you named the account; without --account it would be your own server desk \
         for $0.00.",
    ),
    (
        14,
        |world, _| {
            no_own_answers(world);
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
            assert_eq!(says(&choice, &job), *sentence, "case {number}, turn {turn}");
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
    no_own_answers(&mut world);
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

#[test]
fn traffic_without_a_price_is_never_free() {
    let mut world = world();
    no_own_answers(&mut world);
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
    let text = says(&choice, &job);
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
