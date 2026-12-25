//! Fills an empty home with invented servers, runs and costs, so that the screens can be looked at
//! without a cloud. Nothing in it exists at any provider.
//!
//! ANYRIG_HOME=<an empty folder> cargo run -p anyrig-inventory --example samples

use std::{collections::BTreeMap, env, error::Error};

use anyrig_base::{files, home::Home, node::Node};
use anyrig_caps::cost_of;
use anyrig_store::{Change, Store};
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    money::Usd,
    own::{Asked, Checked, OWN, OwnServer, Reach},
    record::{Body, Copy, CopyOutcome, Direction, RECORD_VERSION, Record, Reservation, Run},
    server::{Account, Beside, Capacity, EndedHow, Server, ServerState, Taking},
    specs::{Gpus, Specs},
};
use jiff::{SignedDuration, Timestamp};

#[path = "samples/looks.rs"]
mod looks;

const CONFIG: &str = r#"# A sample home. Nothing in it is real.
[defaults]
account = "main"
hours = 4

[caps]
day = 40
month = 400

[accounts.main]
provider = "aws"
profile = "sample-main"
region = "us-east-1"
day = 25

[accounts.research]
provider = "google-cloud"
profile = "sample-research"
region = "europe-west4"
month = 150

[accounts.gpu]
provider = "vast-ai"
profile = "sample-gpu"

[servers.homelab]
ssh = "sid@homelab"
description = "Workstation in the office, 32 cores and one GPU"
usd_per_hour = "0.12"

[servers.attic]
ssh = "sid@attic"
description = "Old server for long downloads"

[servers.studio]
ssh = "sid@studio:2222"
description = "It got a new system last week"

[servers.garage]
ssh = "sid@garage"
description = "Written by hand, and nobody has confirmed its host key yet"
"#;

/// Account ID, provider, profile, region, machine type, dollars per hour.
const MACHINES: [(&str, &str, &str, &str, &str, &str); 6] = [
    (
        "111122223333",
        "aws",
        "sample-main",
        "us-east-1",
        "c7a.8xlarge",
        "1.64224",
    ),
    (
        "111122223333",
        "aws",
        "sample-main",
        "us-east-1",
        "m7i.2xlarge",
        "0.4032",
    ),
    (
        "111122223333",
        "aws",
        "sample-main",
        "eu-central-1",
        "g6.4xlarge",
        "1.6539",
    ),
    (
        "sample-research-1",
        "google-cloud",
        "sample-research",
        "europe-west4",
        "c3-standard-44",
        "2.3012",
    ),
    (
        "sample-research-1",
        "google-cloud",
        "sample-research",
        "europe-west4",
        "n2-standard-8",
        "0.4278",
    ),
    (
        "88421",
        "vast-ai",
        "sample-gpu",
        "se",
        "1x RTX 4090",
        "0.38",
    ),
];
const WORK: [(&str, &str, &[&str]); 6] = [
    ("loom-bench", "loom", &["cargo", "bench", "--workspace"]),
    (
        "atlas-train",
        "atlas",
        &["python", "train.py", "--config", "small.yaml"],
    ),
    ("ci-linux", "loom", &["fastgate", "gate", "--all"]),
    ("tile-render", "atlas", &["./render", "--tiles", "all"]),
    ("fuzz-night", "loom", &["cargo", "fuzz", "run", "parser"]),
    ("data-pack", "", &["./pack.sh", "2026-11"]),
];

/// The same numbers on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }
}

struct Samples<'a> {
    write: &'a Change<'a>,
    node: NodeId,
    dice: Dice,
}

/// Minutes from now: when it started, when it ends, and when it was gone.
struct Times {
    started: i64,
    end: i64,
    gone: Option<i64>,
    /// The last thing that happened to its record.
    changed: i64,
    state: ServerState,
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = env::var_os("ANYRIG_HOME").ok_or("Set ANYRIG_HOME to an empty folder")?;
    let home = Home::at(folder.as_ref()).map_err(|e| e.message)?;
    let store = Store::open(&home).map_err(|e| e.message)?;
    let old = store.list(false).map_err(|e| e.message)?;
    if home.config().exists() || !old.sound.is_empty() || !old.damaged.is_empty() {
        return Err("This home is in use. Samples go only into an empty one".into());
    }
    files::write_private(&home.config(), CONFIG.as_bytes()).map_err(|e| e.message)?;
    let node = Node::load(&home).map_err(|e| e.message)?.id;
    let now = Timestamp::now();
    store
        .write(|write| {
            let mut samples = Samples {
                write,
                node: node.clone(),
                dice: Dice(0x2545_f491_4f6c_dd1d),
            };
            samples.past(now)?;
            samples.now(now)?;
            samples.own(now)
        })
        .map_err(|e| e.message)?;
    println!("Filled {}", home.root().display());
    Ok(())
}

impl Samples<'_> {
    /// About two servers a day over the last weeks.
    fn past(&mut self, now: Timestamp) -> Result<(), Refusal> {
        for day in 1..34_i64 {
            for _ in 0..self.dice.below(4) {
                let started = -(day * 24 * 60) + self.pick(600);
                let hours = 1 + self.pick(5);
                let ran = 20 + self.pick(hours * 60 - 20);
                let times = Times {
                    started,
                    end: started + hours * 60,
                    gone: Some(started + ran),
                    changed: started + ran,
                    state: ServerState::Gone,
                };
                let (machine, work) = (self.pick(6) as usize, self.pick(6) as usize);
                self.server(now, machine, work, &times)?;
            }
        }
        Ok(())
    }

    fn now(&mut self, now: Timestamp) -> Result<(), Refusal> {
        for (machine, work, started, end, state) in [
            (0, 0, -96, 144, ServerState::Proved),
            (5, 1, -412, 28, ServerState::Proved),
            (3, 2, -14, 226, ServerState::Proved),
            (1, 5, -241, -1, ServerState::Ending),
            (4, 3, -1, 239, ServerState::Pending),
        ] {
            let times = Times {
                started,
                end,
                gone: None,
                // The one that is ending takes too long, so the screens have a problem to show.
                changed: if state == ServerState::Ending {
                    -14
                } else {
                    started
                },
                state,
            };
            self.server(now, machine, work, &times)?;
        }
        Ok(())
    }

    /// One of the person's own servers that is on, one that is off and one that shows another host key.
    fn own(&mut self, now: Timestamp) -> Result<(), Refusal> {
        let at = |minutes: i64| now + SignedDuration::from_mins(minutes);
        for (name, reach, answered) in [
            ("homelab", Reach::Reachable, -2),
            ("attic", Reach::NotReachable, -3 * 24 * 60),
            ("studio", Reach::AnotherHostKey, -8 * 24 * 60),
        ] {
            let is_big = name == "homelab";
            let checked = Checked {
                at: at(answered),
                system: Some("Linux, Ubuntu 26.04 LTS".to_owned()),
                specs: Specs {
                    cpus: Some(if is_big { 32 } else { 4 }),
                    memory_mib: Some(if is_big { 131_072 } else { 8_192 }),
                    // Nobody can tell for the last one, and the screens say so.
                    gpus: (name != "studio").then_some(Gpus::NONE),
                    arch: None,
                },
                free_memory_mib: Some(if is_big { 97_400 } else { 5_120 }),
                free_disk_mib: Some(if is_big { 1_404_000 } else { 61_000 }),
                load_percent: is_big.then_some(231),
                tools_missing: Some(Vec::new()),
                clock_off_seconds: Some(0),
            };
            let own = OwnServer {
                host_key: format!("ssh-ed25519 sample-of-{name}"),
                fingerprint: format!("SHA256:sample-of-{name}"),
                confirmed_at: at(-20 * 24 * 60),
                asked: Some(Asked { at: at(-2), reach }),
                checked: Some(checked),
                forgotten_at: None,
            };
            let id = self.put_own(name, name, at(-20 * 24 * 60), Body::OwnServer(own))?;
            if !is_big {
                continue;
            }
            for (started, ended) in [(-26 * 60, Some(-22 * 60)), (-35, None)] {
                let run = Run {
                    folder: Some("~/anyrig-work/loom".to_owned()),
                    ended_at: ended.map(at),
                    exit_code: ended.map(|_| 0),
                    price_per_hour: Usd::parse("0.12"),
                    ..Run::new(id.clone(), vec!["cargo".to_owned(), "test".to_owned()])
                };
                self.put_own(name, "loom", at(started), Body::Run(run))?;
            }
        }
        Ok(())
    }

    fn put_own(
        &mut self,
        server: &str,
        name: &str,
        created_at: Timestamp,
        body: Body,
    ) -> Result<RecordId, Refusal> {
        let mut random = [0; 10];
        random[..8].copy_from_slice(&self.dice.below(u64::MAX).to_be_bytes());
        let millis = u64::try_from(created_at.as_millisecond()).unwrap_or(0);
        let id = RecordId::from_parts(millis, random);
        self.write.put(&Record {
            version: RECORD_VERSION,
            id: id.clone(),
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: name.to_owned(),
            description: String::new(),
            project: None,
            account: Account {
                provider: OWN.to_owned(),
                profile: server.to_owned(),
                account_id: self.node.to_string(),
            },
            labels: BTreeMap::new(),
            created_at,
            changed_at: created_at,
            body,
        })?;
        Ok(id)
    }

    fn pick(&mut self, most: i64) -> i64 {
        self.dice.below(most.unsigned_abs().max(1)).cast_signed()
    }

    fn server(
        &mut self,
        now: Timestamp,
        machine: usize,
        work: usize,
        times: &Times,
    ) -> Result<(), Refusal> {
        let at = |minutes: i64| now + SignedDuration::from_mins(minutes);
        let (account_id, provider, profile, region, server_type, price) = MACHINES[machine];
        let (name, project, command) = WORK[work];
        let price = Usd::parse(price).unwrap_or_default();
        let cost = |from, to| cost_of(price, at(from), at(to));
        let account = Account {
            provider: provider.to_owned(),
            profile: profile.to_owned(),
            account_id: account_id.to_owned(),
        };
        let proved = !matches!(times.state, ServerState::Pending);
        let server = Server {
            state: times.state,
            provider_id: Some(format!("sample-{}", self.dice.below(1 << 32))),
            parts: Vec::new(),
            region: region.to_owned(),
            server_type: server_type.to_owned(),
            capacity: if machine == 5 {
                Capacity::Spot
            } else {
                Capacity::OnDemand
            },
            price_per_hour: price,
            own_price: None,
            after_end_per_hour: None,
            beside: Beside::default(),
            reserved_end: at(times.end),
            proved_end: proved.then(|| at(times.end)),
            started_at: Some(at(times.started)),
            gone_at: times.gone.map(at),
            is_end_unknown: false,
            is_linked: false,
            not_running_since: None,
            request: None,
            group: None,
            job: None,
            from: None,
            taking: Taking {
                gives_notice: (machine == 5).then_some(true),
                ended_how: times.gone.map(|_| EndedHow::ByItself),
                ..Taking::default()
            },
        };
        let mut put = |minutes: i64, name: &str, body: Body| -> Result<RecordId, Refusal> {
            let created_at = at(minutes);
            let mut random = [0; 10];
            random[..8].copy_from_slice(&self.dice.below(u64::MAX).to_be_bytes());
            let millis = u64::try_from(created_at.as_millisecond()).unwrap_or(0);
            let id = RecordId::from_parts(millis, random);
            self.write.put(&Record {
                version: RECORD_VERSION,
                id: id.clone(),
                owner: self.node.clone(),
                requester: self.node.clone(),
                name: name.to_owned(),
                description: String::new(),
                project: (!project.is_empty()).then(|| project.to_owned()),
                account: account.clone(),
                labels: BTreeMap::from([("purpose".to_owned(), "sample".to_owned())]),
                created_at,
                changed_at: at(minutes.max(times.changed)),
                body,
            })?;
            Ok(id)
        };
        let id = put(times.started, name, Body::Server(server))?;
        let reservation = Reservation {
            server: id.clone(),
            amount: cost(times.started, times.end)?,
            spent: times
                .gone
                .map(|gone| cost(times.started, gone))
                .transpose()?,
        };
        put(times.started, name, Body::Reservation(reservation))?;
        if !proved {
            return Ok(());
        }
        let until = times.gone.unwrap_or(0);
        let copied = Copy {
            server: id.clone(),
            direction: Direction::Push,
            from: format!("~/projects/{name}"),
            to: format!("~/{name}"),
            files: Some(1284),
            bytes: Some(48_213_991),
            outcome: Some(CopyOutcome::Whole),
            ended_at: Some(at(times.started + 3)),
            cleaned_at: None,
        };
        put(times.started + 2, name, Body::Copy(copied))?;
        // The work on the open Vast.ai one ended hours ago, so that the screens have an idle server to show.
        let left_alone = machine == 5 && times.gone.is_none();
        let until = if left_alone { -130 } else { until };
        if times.gone.is_none() {
            looks::add(self.write, (&id, machine), (now, times.started, until))?;
        }
        let ended = times.gone.is_some() || left_alone || times.state == ServerState::Ending;
        let run = Run {
            folder: Some(format!("~/{name}")),
            ended_at: ended.then(|| at(until - 2)),
            exit_code: ended.then_some(i32::from(work == 4)),
            ..Run::new(id, command.iter().map(|word| (*word).to_owned()).collect())
        };
        put(times.started + 4, name, Body::Run(run)).map(drop)
    }
}
