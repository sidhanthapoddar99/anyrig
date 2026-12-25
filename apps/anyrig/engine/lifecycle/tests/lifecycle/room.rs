//! What a start and an extension allow is exactly what the screens show as left, to the millionth of a
//! dollar, whatever the records hold.

use std::{collections::BTreeMap, thread};

use anyrig_base::random;
use anyrig_fake::{NAME, PRICE, REGION, TYPE};
use anyrig_inventory::view::{Limit, Snapshot};
use anyrig_lifecycle::{Request, Started};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, RECORD_VERSION, Record, Reservation, Run, Said, Statement},
    server::{Account, Beside, Capacity, Server, ServerState},
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use crate::{
    races::wait_for,
    rig::{Rig, request},
};

const ROUNDS: u64 = 300;
const SIDE_BY_SIDE: usize = 8;
const ZONES: [&str; 4] = ["UTC", "Asia/Kolkata", "America/New_York", "Pacific/Apia"];
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// The two accounts of the config, and a login that stands there no more.
const PROFILES: [&str; 3] = ["test", "other", "stray"];
/// The rows of `Snapshot::limits`: the day and the month of all accounts, of `other` and of `test`.
const ROWS: usize = 6;
/// Those that cover the server of a request.
const COVERING: [usize; 4] = [0, 1, 4, 5];

/// How often each way was walked.
#[derive(Debug, Default)]
struct Counts {
    through: u32,
    refused: u32,
    unknown: u32,
}

impl Counts {
    fn and(self, other: Self) -> Self {
        Self {
            through: self.through + other.through,
            refused: self.refused + other.refused,
            unknown: self.unknown + other.unknown,
        }
    }
}

/// The same numbers on every run, for the same seed.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    fn one_in(&mut self, many: u64) -> bool {
        self.below(many) == 0
    }

    fn seconds(&mut self, most: u64) -> SignedDuration {
        SignedDuration::from_secs(self.below(most).cast_signed())
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        let which = self.below(all.len() as u64);
        all[usize::try_from(which).expect("a small number")]
    }
}

fn put(
    rig: &Rig,
    profile: &str,
    created_at: Timestamp,
    changed_at: Timestamp,
    body: Body,
) -> RecordId {
    let record = Record {
        version: RECORD_VERSION,
        id: random::record_id(created_at).expect("an ID"),
        owner: rig.node.clone(),
        requester: rig.node.clone(),
        name: "old".to_owned(),
        description: String::new(),
        project: None,
        account: Account {
            provider: NAME.to_owned(),
            profile: profile.to_owned(),
            account_id: "account-1".to_owned(),
        },
        labels: BTreeMap::new(),
        created_at,
        changed_at,
        body,
    };
    let written = rig.store.write(|write| write.put(&record));
    written.expect("written");
    record.id
}

/// One server that an earlier anyrig left, in any state it can stop in.
fn old_server(rig: &Rig, dice: &mut Dice, now: Timestamp) {
    let profile = dice.of(&PROFILES);
    let ago = dice.of(&[HOUR, DAY + HOUR, 40 * DAY]);
    let created = now - dice.seconds(ago);
    let started = created + dice.seconds(60);
    let end = created + SignedDuration::from_secs(60) + dice.seconds(DAY);
    let state = dice.of(&[
        ServerState::Gone,
        ServerState::Gone,
        ServerState::Gone,
        ServerState::Wanted,
        ServerState::Pending,
        ServerState::Proved,
        ServerState::Ending,
    ]);
    let price = Usd::from_micros(dice.below(5_000_000));
    let is_gone = state == ServerState::Gone;
    let gone = (started + dice.seconds(DAY)).min(now.max(started));
    // One that was never seen can be ended too, and then nobody knows when it started.
    let is_unseen = state == ServerState::Wanted || dice.one_in(12);
    let changed = if is_gone { gone } else { created };
    let id = put(
        rig,
        profile,
        created,
        changed,
        Body::Server(Server {
            state,
            provider_id: (!is_unseen).then(|| "old-1".to_owned()),
            parts: Vec::new(),
            region: REGION.to_owned(),
            server_type: TYPE.to_owned(),
            capacity: Capacity::OnDemand,
            price_per_hour: price,
            own_price: None,
            after_end_per_hour: None,
            beside: Beside::default(),
            reserved_end: end,
            proved_end: (state == ServerState::Proved).then_some(end),
            started_at: (!is_unseen).then_some(started),
            gone_at: is_gone.then_some(gone),
            is_end_unknown: false,
            is_linked: false,
            not_running_since: None,
            request: None,
            group: None,
            job: None,
            from: None,
            taking: anyrig_types::server::Taking::default(),
        }),
    );
    let mut damaged = vec![id.clone()];
    if !dice.one_in(20) {
        let reservation = Reservation {
            server: id.clone(),
            amount: Usd::from_micros(dice.below(20_000_000)),
            spent: is_gone.then(|| Usd::from_micros(dice.below(20_000_000))),
        };
        let body = Body::Reservation(reservation);
        damaged.push(put(rig, profile, created, changed, body));
    }
    // What damages a run hides no cost.
    let run = Run::new(id.clone(), vec!["true".to_owned()]);
    let run = put(rig, profile, created, changed, Body::Run(run));
    if dice.one_in(3) {
        damage(rig, &run);
    }
    if dice.one_in(20) {
        let which = dice.below(damaged.len() as u64);
        damage(
            rig,
            &damaged[usize::try_from(which).expect("a small number")],
        );
        // Sometimes a person has said what it did cost.
        if dice.one_in(2) {
            let statement = Statement {
                of: id.to_string(),
                until: changed,
                said: vec![Said {
                    amount: Usd::from_micros(dice.below(20_000_000)),
                    by: "somebody".to_owned(),
                    at: now,
                }],
            };
            put(rig, profile, now, now, Body::Statement(statement));
        }
    }
}

fn damage(rig: &Rig, id: &RecordId) {
    let changed = rusqlite::Connection::open(rig.home.database())
        .and_then(|its| its.execute("UPDATE records SET body = 'x' WHERE id = ?1", [id.as_str()]))
        .expect("damaged");
    assert_eq!(changed, 1);
}

/// Sets the six caps, each in the order of `Snapshot::limits`.
fn set_caps(rig: &mut Rig, caps: [Option<Usd>; ROWS]) {
    let line = |name: &str, cap: Option<Usd>| {
        cap.map_or_else(String::new, |cap| {
            let micros = cap.micros();
            format!(
                "{name} = \"{}.{:06}\"\n",
                micros / 1_000_000,
                micros % 1_000_000
            )
        })
    };
    let [day, month, other_day, other_month, test_day, test_month] = caps;
    let mut text = format!("[caps]\n{}{}", line("day", day), line("month", month));
    for (name, day, month) in [
        ("other", other_day, other_month),
        ("test", test_day, test_month),
    ] {
        text += &format!(
            "\n[accounts.{name}]\nprovider = \"{NAME}\"\nprofile = \"{name}\"\n{}{}",
            line("day", day),
            line("month", month)
        );
    }
    rig.configure(&text);
}

fn taken(row: &Limit) -> u64 {
    row.used.micros() + row.reserved.micros()
}

/// What the screens promise for something that adds this much.
fn promised(snapshot: &Snapshot, adds: Usd) -> Result<(), &'static [Cause]> {
    let rows = COVERING.map(|row| &snapshot.limits[row]);
    let capped: Vec<_> = rows.into_iter().filter(|row| row.cap.is_some()).collect();
    if capped.is_empty() {
        return Err(&[Cause::NoCap]);
    }
    if capped.iter().any(|row| row.at_least) {
        return Err(&[Cause::RecordDamaged, Cause::CannotTell]);
    }
    if capped.iter().any(|row| row.left < Some(adds)) {
        return Err(&[Cause::CapReached]);
    }
    Ok(())
}

fn assert_kept<T>(promised: &Result<(), &[Cause]>, got: &Result<T, Refusal>, what: &str) {
    match (promised, got) {
        (Ok(()), Ok(_)) => {}
        (Err(causes), Err(refusal)) if causes.contains(&refusal.cause) => {}
        (_, got) => panic!(
            "{what}: promised {promised:?}, got {:?}",
            got.as_ref().err()
        ),
    }
}

/// Caps that leave exactly this much under one of them, and more or no cap under the others. A cap that
/// covers other servers only may have no room at all.
fn exact(dice: &mut Dice, snapshot: &Snapshot, adds: Usd) -> ([Option<Usd>; ROWS], usize) {
    let mut caps = [None; ROWS];
    for (cap, row) in caps.iter_mut().zip(&snapshot.limits) {
        if dice.one_in(2) {
            let more = dice.below(5_000_000);
            *cap = Some(Usd::from_micros(taken(row) + adds.micros() + more));
        }
    }
    caps[2] = Some(Usd::from_micros(1));
    let target = dice.of(&COVERING);
    let least = taken(&snapshot.limits[target]) + adds.micros();
    caps[target] = Some(Usd::from_micros(least));
    (caps, target)
}

#[test]
fn a_start_and_an_extension_find_exactly_the_room_that_the_screens_show() {
    // Each round has a home and a cloud of its own, so they can run side by side.
    let counts = thread::scope(|scope| {
        let all: Vec<_> = (0..SIDE_BY_SIDE)
            .map(|which| {
                scope.spawn(move || {
                    let mut its = Counts::default();
                    for number in (1..=ROUNDS).skip(which).step_by(SIDE_BY_SIDE) {
                        wait_for(round(number, &mut its));
                    }
                    its
                })
            })
            .collect();
        let all = all.into_iter().map(|one| one.join().expect("no panic"));
        all.fold(Counts::default(), Counts::and)
    });
    // Every way is walked often, or this test proves little.
    assert!(
        counts.through > 120 && counts.refused > 100 && counts.unknown > 30,
        "{counts:?}"
    );
}

async fn round(round: u64, counts: &mut Counts) {
    let mut dice = Dice(round.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut rig = Rig::new();
    rig.zone = TimeZone::get(dice.of(&ZONES)).expect("a zone");
    rig.fake.pass_time(dice.seconds(400 * DAY));
    let now = rig.end_time(0);
    for _ in 0..dice.below(9) {
        old_server(&rig, &mut dice, now);
    }
    set_caps(&mut rig, [None; ROWS]);

    let request = Request {
        // An hour is the shortest that a server may be asked for, and a day the longest.
        time: SignedDuration::from_hours(1) + dice.seconds(DAY - 3601),
        ..request()
    };

    let adds = PRICE.per_hour_for(request.time).expect("a small sum");
    let (mut caps, target) = exact(&mut dice, &rig.snapshot(), adds);

    // A millionth less than it needs.
    let fits = caps[target];
    caps[target] = fits.map(|cap| cap.less(Usd::from_micros(1)));
    set_caps(&mut rig, caps);
    let before = rig.snapshot();
    let promise = promised(&before, adds);
    assert!(promise.is_err(), "round {round}");
    assert_kept(&promise, &rig.life().start(&request).await, "too little");
    assert_eq!(rig.fake.starts(), 0, "round {round}");

    caps[target] = fits;
    set_caps(&mut rig, caps);
    let before = rig.snapshot();
    let promise = promised(&before, adds);
    let started = rig.life().start(&request).await;
    assert_kept(&promise, &started, &format!("round {round}, just enough"));
    let Ok(Started { record, .. }) = started else {
        assert_ne!(promise, Err([Cause::CapReached].as_slice()), "it did fit");
        counts.unknown += 1;
        return;
    };
    let after = rig.snapshot();
    for row in COVERING {
        let (before, after) = (&before.limits[row], &after.limits[row]);
        assert_eq!(taken(after), taken(before) + adds.micros(), "round {round}");
    }
    assert_eq!(after.limits[target].left, Some(Usd::ZERO), "round {round}");
    counts.through += 1;

    counts.refused += extend(&mut rig, &mut dice, &record, round).await;
    rig.life().end(&record.id).await.expect("ended");
}

/// Extends the server with a millionth too little under one cap, and then with just enough. Gives how many
/// were refused.
async fn extend(rig: &mut Rig, dice: &mut Dice, record: &Record, round: u64) -> u32 {
    let server = record.server().expect("a server");
    let started = server.started_at.expect("it started");
    let runs = server.reserved_end.duration_since(started).as_secs();
    rig.fake.pass_time(dice.seconds(runs.unsigned_abs().max(1)));
    // Later than its old end, and never later than a day from now.
    let runs_on = server.reserved_end.duration_since(rig.end_time(0));
    let most = DAY - 1 - runs_on.as_secs().unsigned_abs();
    let end = server.reserved_end + SignedDuration::from_secs(1) + dice.seconds(most);
    let set_aside = |rig: &Rig| {
        let snapshot = rig.snapshot();
        let mut servers = snapshot.servers.iter();
        let its = servers.find(|one| one.id == record.id).expect("listed");
        (its.cost_so_far, its.most_it_can_cost.expect("reserved"))
    };
    let (_, old) = set_aside(rig);
    let all = PRICE
        .per_hour_for(
            end.duration_since(started)
                .max(SignedDuration::from_hours(1)),
        )
        .expect("a small sum");
    let adds = all.less(old);
    let (mut caps, target) = exact(dice, &rig.snapshot(), adds);
    let fits = caps[target];
    let mut refused = 0;
    if adds > Usd::ZERO {
        caps[target] = fits.map(|cap| cap.less(Usd::from_micros(1)));
        set_caps(rig, caps);
        let (promise, records) = (promised(&rig.snapshot(), adds), rig.store.list(false));
        let extended = rig.life().extend(&record.id, end).await;
        assert_kept(
            &promise,
            &extended,
            &format!("round {round}, extended too far"),
        );
        assert_eq!(rig.store.list(false), records, "a refusal changes nothing");
        refused += 1;
    }
    caps[target] = fits;
    set_caps(rig, caps);
    let promise = promised(&rig.snapshot(), adds);
    let extended = rig.life().extend(&record.id, end).await;
    assert_kept(&promise, &extended, &format!("round {round}, extended"));
    if extended.is_err() {
        assert_ne!(promise, Err([Cause::CapReached].as_slice()), "it did fit");
        return refused;
    }
    assert_eq!(rig.snapshot().limits[target].left, Some(Usd::ZERO));
    assert_eq!(set_aside(rig).1, all, "round {round}");
    refused
}
