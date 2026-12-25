//! What work on jobs needs: the home's records, the config, the clock and a way to every provider.

use std::path::{Path, PathBuf};

use anyrig_access::{Host, LIMITS};
use anyrig_base::{clock::Clock, home::Home, lock::Lock, node::Node};
use anyrig_config::Config;
use anyrig_lifecycle::{Lifecycle, PATIENCE};
use anyrig_provider_contract::Provider;
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    record::Record,
};
use jiff::{Timestamp, tz::TimeZone};

use crate::{
    job::Job,
    table::{self, Listed, Save},
};

/// The providers of this program and the clock that goes with them. The program hands them in, because the
/// engine names none.
#[derive(Clone, Copy, Debug)]
pub struct Ways {
    /// The names that an account in config.toml may use.
    pub names: &'static [&'static str],
    /// Opens the one with this name and this login, for the home in this folder.
    pub open: fn(&str, &str, &Path) -> Result<Box<dyn Provider>, Refusal>,
    pub clock: fn(&Path) -> Box<dyn Clock>,
}

pub struct Jobs {
    pub home: Home,
    pub store: Store,
    pub node: NodeId,
    pub config: Config,
    pub(crate) ways: Ways,
    zone: TimeZone,
    clock: Box<dyn Clock>,
}

impl Jobs {
    /// Opens the records. An error in config.toml keeps nobody away from a job that runs, and then no further
    /// server starts for one.
    pub fn open(ways: Ways, home: Home) -> Result<Self, Refusal> {
        let config = Config::read(&home.config(), ways.names).unwrap_or_default();
        Ok(Self {
            node: Node::load(&home)?.id,
            store: Store::open(&home)?,
            clock: (ways.clock)(home.root()),
            zone: TimeZone::system(),
            ways,
            home,
            config,
        })
    }

    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    pub(crate) async fn sleep(&self, time: jiff::SignedDuration) {
        self.clock.sleep(time).await;
    }

    pub(crate) const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    pub(crate) fn provider(&self, name: &str, profile: &str) -> Result<Box<dyn Provider>, Refusal> {
        (self.ways.open)(name, profile, self.home.root())
    }

    pub(crate) fn life<'a>(
        &'a self,
        config: &'a Config,
        provider: &'a dyn Provider,
    ) -> Lifecycle<'a> {
        Lifecycle {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            config,
            zone: &self.zone,
            clock: &*self.clock,
            provider,
            patience: PATIENCE,
            limits: LIMITS,
            progress: &|_| {},
        }
    }

    pub(crate) fn host<'a>(&'a self, record: &'a Record) -> Host<'a> {
        Host {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &*self.clock,
            record,
            limits: LIMITS,
        }
    }

    /// The record of a job's server.
    pub(crate) fn server(&self, id: &RecordId) -> Result<Record, Refusal> {
        match self.store.get(id)? {
            Some(Row::Sound(record)) => Ok(*record),
            Some(Row::Damaged(_)) => Err(Refusal::new(
                Cause::RecordDamaged,
                format!("The record of server {id} cannot be read"),
                "It still ends by itself. Look at it: anyrig ps",
            )),
            None => Err(Refusal::new(
                Cause::NotFound,
                format!("There is no record of server {id}"),
                "See the servers: anyrig ps",
            )),
        }
    }

    pub fn list(&self, only_open: bool) -> Result<Listed, Refusal> {
        if only_open {
            table::open(&self.store)
        } else {
            table::list(&self.store, "")
        }
    }

    /// The job with this ID, or with an ID that begins so. More than one is a refusal, because a guess could
    /// stop another's work.
    pub fn find(&self, text: &str) -> Result<Job, Refusal> {
        let listed = self.list(false)?;
        let begins = |id: &str| id.eq_ignore_ascii_case(text) || starts(id, text);
        let mut found = listed
            .sound
            .into_iter()
            .filter(|job| begins(job.id.as_str()));
        if let Some(damaged) = listed.damaged.iter().find(|one| begins(&one.id)) {
            return Err(damaged.refusal());
        }
        let Some(job) = found.next() else {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("No job has the ID {}", anyrig_types::words::clean(text)),
                "See all of them: anyrig jobs --all",
            ));
        };
        if found.next().is_some() {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("More than one job has an ID that begins with {text}"),
                "Give more of the ID: anyrig jobs --all",
            ));
        }
        Ok(job)
    }

    pub fn get(&self, id: &RecordId) -> Result<Job, Refusal> {
        table::get(&self.store, id)?.ok_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                format!("There is no job {id}"),
                "See all of them: anyrig jobs --all",
            )
        })
    }

    pub fn saves(&self, id: &RecordId) -> Result<Vec<Save>, Refusal> {
        table::saves(&self.store, id)
    }

    /// The files here that hold what a job printed on each of its servers, oldest first. Each server counts its
    /// output from zero, so each one has files of its own.
    pub fn output_files(&self, job: &Job) -> Vec<[PathBuf; 2]> {
        (0..=job.before.len())
            .map(|number| self.files_on(&job.id, number))
            .collect()
    }

    pub(crate) fn files_on(&self, id: &RecordId, number: usize) -> [PathBuf; 2] {
        if number == 0 {
            return [self.home.stdout(id), self.home.stderr(id)];
        }
        let folder = self.home.run(id).join(format!("server-{}", number + 1));
        [folder.join("stdout"), folder.join("stderr")]
    }

    /// Held while a job is looked at or changed. Nothing when another program does it just now.
    pub(crate) fn lock(&self, id: &RecordId) -> Result<Option<Lock>, Refusal> {
        Lock::try_take(&self.home.lock(&format!("job-{id}")))
    }

    /// Held by the only program that writes the output of a job.
    pub(crate) fn output_lock(&self, id: &RecordId) -> Result<Option<Lock>, Refusal> {
        Lock::try_take(&self.home.lock(&format!("job-{id}-out")))
    }

    pub(crate) fn keep(&self, job: &mut Job) -> Result<(), Refusal> {
        job.changed_at = self.now();
        table::put(&self.store, job)
    }
}

fn starts(id: &str, text: &str) -> bool {
    text.len() >= 4
        && id
            .get(..text.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(text))
}
