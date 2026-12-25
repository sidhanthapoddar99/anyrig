//! Servers of the last weeks and of now, and three that were started together.

use std::collections::BTreeMap;

use anyrig_types::{
    cause::Refusal,
    id::RecordId,
    money::Usd,
    record::{Body, Copy, CopyOutcome, Direction, Reservation, Run},
    server::{Account, Beside, Capacity, EndedHow, Group, RequestKey, Server, ServerState, Taking},
};
use jiff::SignedDuration;

use crate::{About, Samples, looks};

/// Account ID, provider, profile, region, machine type, dollars per hour.
pub(super) const MACHINES: [(&str, &str, &str, &str, &str, &str); 7] = [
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
    (
        "111122223333",
        "aws",
        "sample-main",
        "us-east-1",
        "c7a.2xlarge",
        "0.41056",
    ),
];
/// The places of some of them in that list.
pub(super) const GENERAL: usize = 1;
pub(super) const GPU: usize = 2;
pub(super) const VAST: usize = 5;
pub(super) const SMALL: usize = 6;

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

/// Minutes from now: when it started, when it ends, and when it was gone.
#[derive(Clone, Copy)]
pub(super) struct Times {
    pub(super) started: i64,
    pub(super) end: i64,
    pub(super) gone: Option<i64>,
    /// The last thing that happened to its record.
    pub(super) changed: i64,
    pub(super) state: ServerState,
}

impl Times {
    pub(super) const fn open(started: i64, end: i64) -> Self {
        Self {
            started,
            end,
            gone: None,
            changed: started,
            state: ServerState::Proved,
        }
    }

    pub(super) const fn gone(started: i64, end: i64, gone: i64) -> Self {
        Self {
            gone: Some(gone),
            changed: gone,
            state: ServerState::Gone,
            ..Self::open(started, end)
        }
    }
}

/// What a server is started with, beside its machine and its times.
#[derive(Default)]
pub(super) struct Wanted<'a> {
    pub(super) name: &'a str,
    pub(super) description: &'a str,
    pub(super) project: &'a str,
    /// The key that says which fleet, pool or model it is for.
    pub(super) key: Option<String>,
    pub(super) group: Option<Group>,
    pub(super) ended_how: Option<EndedHow>,
}

/// One that was rented, as a bill needs it.
pub(super) struct Rented {
    pub(super) id: RecordId,
    pub(super) machine: usize,
    pub(super) provider_id: String,
    pub(super) started: i64,
    /// Until when it ran, up to now.
    pub(super) until: i64,
}

pub(super) fn account_of(machine: usize) -> Account {
    let (account_id, provider, profile, ..) = MACHINES[machine];
    Account {
        provider: provider.to_owned(),
        profile: profile.to_owned(),
        account_id: account_id.to_owned(),
    }
}

pub(super) fn price_of(machine: usize) -> Usd {
    Usd::parse(MACHINES[machine].5).unwrap_or_default()
}

/// What it costs for so many minutes. Every start costs an hour at least.
pub(super) fn cost(machine: usize, minutes: i64) -> Usd {
    let time = SignedDuration::from_mins(minutes.max(60));
    price_of(machine).per_hour_for(time).unwrap_or_default()
}

impl Samples<'_> {
    /// About two servers a day over the last weeks.
    pub(super) fn past(&mut self) -> Result<(), Refusal> {
        for day in 1..34_i64 {
            for _ in 0..self.dice.below(4) {
                let started = -(day * 24 * 60) + self.pick(600);
                let hours = 1 + self.pick(5);
                let ran = 20 + self.pick(hours * 60 - 20);
                let times = Times::gone(started, started + hours * 60, started + ran);
                let (machine, work) = (self.pick(6) as usize, self.pick(6) as usize);
                self.worked(machine, work, times)?;
            }
        }
        Ok(())
    }

    pub(super) fn open(&mut self) -> Result<(), Refusal> {
        for (machine, work, started, end, state) in [
            (0, 0, -96, 144, ServerState::Proved),
            (5, 1, -412, 28, ServerState::Proved),
            (3, 2, -14, 226, ServerState::Proved),
            (1, 5, -241, -1, ServerState::Ending),
            (4, 3, -1, 239, ServerState::Pending),
        ] {
            // The one that is ending takes too long, so the screens have a problem to show.
            let is_ending = state == ServerState::Ending;
            let times = Times {
                changed: if is_ending { -14 } else { started },
                state,
                ..Times::open(started, end)
            };
            self.worked(machine, work, times)?;
        }
        Ok(())
    }

    /// Three that were started together and run, and two that are gone.
    pub(super) fn groups(&mut self) -> Result<(), Refusal> {
        for (name, project, asked, times) in [
            ("sweep", "atlas", 3, Times::open(-52, 128)),
            ("parity", "loom", 2, Times::gone(-3_100, -2_920, -2_964)),
        ] {
            let id = self.id(times.started);
            for number in 1..=asked {
                let group = Group {
                    id: id.clone(),
                    name: name.to_owned(),
                    number,
                    asked,
                };
                let wanted = Wanted {
                    name: &format!("{name}-{number}"),
                    description: "One part of a sweep over the settings",
                    project,
                    group: Some(group),
                    ..Wanted::default()
                };
                let its = if number == 1 {
                    id.clone()
                } else {
                    self.id(times.started)
                };
                self.rent(its, SMALL, wanted, times)?;
            }
        }
        Ok(())
    }

    /// A server with the money that is set aside for it.
    pub(super) fn rent(
        &mut self,
        id: RecordId,
        machine: usize,
        wanted: Wanted<'_>,
        times: Times,
    ) -> Result<RecordId, Refusal> {
        let (.., region, server_type, _) = MACHINES[machine];
        let is_spot = machine == VAST;
        let is_proved = !matches!(times.state, ServerState::Pending);
        let provider_id = format!("sample-{}", self.dice.below(1 << 32));
        let time = SignedDuration::from_mins(times.end - times.started);
        let how = wanted.ended_how.unwrap_or(EndedHow::ByItself);
        let mut labels = BTreeMap::from([("purpose".to_owned(), "sample".to_owned())]);
        if let Some(group) = &wanted.group {
            labels.insert(Group::LABEL.to_owned(), group.name.clone());
        }
        let server = Server {
            state: times.state,
            provider_id: Some(provider_id.clone()),
            parts: Vec::new(),
            region: region.to_owned(),
            server_type: server_type.to_owned(),
            capacity: if is_spot {
                Capacity::Spot
            } else {
                Capacity::OnDemand
            },
            price_per_hour: price_of(machine),
            own_price: None,
            after_end_per_hour: None,
            beside: Beside::default(),
            reserved_end: self.at(times.end),
            proved_end: is_proved.then(|| self.at(times.end)),
            started_at: Some(self.at(times.started)),
            gone_at: times.gone.map(|gone| self.at(gone)),
            is_end_unknown: false,
            is_linked: false,
            not_running_since: None,
            request: wanted.key.map(|key| RequestKey { key, time }),
            group: wanted.group,
            job: None,
            from: None,
            taking: Taking {
                gives_notice: is_spot.then_some(true),
                ended_how: times.gone.map(|_| how),
                ..Taking::default()
            },
        };
        let about = || About {
            name: wanted.name,
            description: wanted.description,
            project: wanted.project,
            account: account_of(machine),
            labels: labels.clone(),
            created: times.started,
            changed: times.changed,
        };
        let id = self.put_as(id, about(), Body::Server(server))?;
        let reservation = Reservation {
            server: id.clone(),
            amount: cost(machine, times.end - times.started),
            spent: times.gone.map(|gone| cost(machine, gone - times.started)),
        };
        self.put(about(), Body::Reservation(reservation))?;
        self.rented.push(Rented {
            id: id.clone(),
            machine,
            provider_id,
            started: times.started,
            until: times.gone.unwrap_or(0),
        });
        Ok(id)
    }

    /// A server that got a folder and ran a command.
    fn worked(&mut self, machine: usize, work: usize, times: Times) -> Result<(), Refusal> {
        let (name, project, command) = WORK[work];
        let wanted = Wanted {
            name,
            project,
            ..Wanted::default()
        };
        let id = self.id(times.started);
        let id = self.rent(id, machine, wanted, times)?;
        if times.state == ServerState::Pending {
            return Ok(());
        }
        let about = |created: i64| About {
            name,
            description: "",
            project,
            account: account_of(machine),
            labels: BTreeMap::new(),
            created,
            changed: times.changed,
        };
        let copied = Copy {
            server: id.clone(),
            direction: Direction::Push,
            from: format!("~/projects/{name}"),
            to: format!("~/{name}"),
            files: Some(1284),
            bytes: Some(48_213_991),
            outcome: Some(CopyOutcome::Whole),
            ended_at: Some(self.at(times.started + 3)),
            cleaned_at: None,
        };
        self.put(about(times.started + 2), Body::Copy(copied))?;
        // The work on the open Vast.ai one ended hours ago, so that the screens have an idle server to show.
        let left_alone = machine == VAST && times.gone.is_none();
        let until = if left_alone {
            -130
        } else {
            times.gone.unwrap_or(0)
        };
        if times.gone.is_none() {
            looks::add(self.write, (&id, machine), (self.now, times.started, until))?;
        }
        let ended = times.gone.is_some() || left_alone || times.state == ServerState::Ending;
        let run = Run {
            folder: Some(format!("~/{name}")),
            ended_at: ended.then(|| self.at(until - 2)),
            exit_code: ended.then_some(i32::from(work == 4)),
            ..Run::new(id, command.iter().map(|word| (*word).to_owned()).collect())
        };
        self.put(about(times.started + 4), Body::Run(run)).map(drop)
    }
}
