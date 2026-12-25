//! What work on jobs needs: the engine with the home, its records and a way to every provider, and which files here
//! belong to a job.

use std::path::PathBuf;

use anyrig_access::Host;
use anyrig_actions::Engine;
use anyrig_base::lock::Lock;
use anyrig_provider_contract::Provider;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    job::Job,
    table::{self, Listed, Save},
};

/// The background jobs of a home. Everything that starts, ends or reaches a server goes through the engine, like the
/// same thing for a person.
#[derive(Clone, Copy)]
pub struct Jobs<'e> {
    pub(crate) engine: &'e Engine,
}

impl<'e> Jobs<'e> {
    pub const fn of(engine: &'e Engine) -> Self {
        Self { engine }
    }

    pub fn now(&self) -> Timestamp {
        self.engine.now()
    }

    pub(crate) async fn sleep(&self, time: SignedDuration) {
        self.engine.sleep(time).await;
    }

    /// The provider that a server or a bucket was made at, with the same login.
    pub(crate) fn provider_of(&self, record: &Record) -> Result<Box<dyn Provider>, Refusal> {
        let account = &record.account;
        self.engine.provider(&account.provider, &account.profile)
    }

    pub(crate) fn host<'a>(&'a self, record: &'a Record) -> Host<'a> {
        self.engine.host(record)
    }

    /// The record of a job's server.
    pub(crate) fn server(&self, id: &RecordId) -> Result<Record, Refusal> {
        match self.engine.store.get(id)? {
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
            table::open(&self.engine.store)
        } else {
            table::list(&self.engine.store, "")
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
        table::get(&self.engine.store, id)?.ok_or_else(|| {
            Refusal::new(
                Cause::NotFound,
                format!("There is no job {id}"),
                "See all of them: anyrig jobs --all",
            )
        })
    }

    pub fn saves(&self, id: &RecordId) -> Result<Vec<Save>, Refusal> {
        table::saves(&self.engine.store, id)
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
            return [self.engine.home.stdout(id), self.engine.home.stderr(id)];
        }
        let folder = self
            .engine
            .home
            .run(id)
            .join(format!("server-{}", number + 1));
        [folder.join("stdout"), folder.join("stderr")]
    }

    /// Held while a job is looked at or changed. Nothing when another program does it just now.
    pub(crate) fn lock(&self, id: &RecordId) -> Result<Option<Lock>, Refusal> {
        Lock::try_take(&self.engine.home.lock(&format!("job-{id}")))
    }

    /// Held by the only program that writes the output of a job.
    pub(crate) fn output_lock(&self, id: &RecordId) -> Result<Option<Lock>, Refusal> {
        Lock::try_take(&self.engine.home.lock(&format!("job-{id}-out")))
    }

    pub(crate) fn keep(&self, job: &mut Job) -> Result<(), Refusal> {
        job.changed_at = self.now();
        table::put(&self.engine.store, job)
    }
}

fn starts(id: &str, text: &str) -> bool {
    // Every ID has the same first letters, so those alone name none.
    text.len() >= "rec_".len() + 4
        && id
            .get(..text.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(text))
}
