//! The server of a job, which ends it once its work is done.
//!
//! While the job is at work its program holds a lock. The system frees the lock when the program dies, so a
//! free one says that nobody is left to end the server, and the next recovery does it, in the background service or
//! in whichever command comes first.

use anyrig_base::{files, home::Home, lock::Lock};
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

use crate::{Lifecycle, not_a_server};

/// Says that a job is at work, for as long as it is held.
#[derive(Debug)]
pub struct AtWork {
    /// The job, for the request of its server.
    pub id: RecordId,
    lock: Lock,
}

impl AtWork {
    /// Taken before the server is asked for, so that it never stands there without its job.
    pub fn begin(home: &Home, id: RecordId) -> Result<Self, Refusal> {
        let lock = Lock::try_take(&home.lock(id.as_str()))?;
        let lock = lock.ok_or_else(|| Refusal::internal("Two jobs have the same ID"))?;
        Ok(Self { id, lock })
    }

    /// Whether the program of this job died before it had ended its server.
    pub fn is_left(home: &Home, job: &RecordId) -> Result<bool, Refusal> {
        Lock::is_held(&home.lock(job.as_str())).map(|is_held| !is_held)
    }

    /// Once no open server belongs to it any more.
    pub fn is_done(self, home: &Home) -> Result<(), Refusal> {
        drop(self.lock);
        files::remove(&home.lock(self.id.as_str()))
    }
}

impl Lifecycle<'_> {
    /// From now on the server belongs to no job, and runs until its own end.
    pub async fn leave_running(&self, id: &RecordId) -> Result<Record, Refusal> {
        let _lock = self.lock(id.as_str()).await?;
        let Some(Row::Sound(record)) = self.store.get(id)? else {
            return Err(not_a_server(id));
        };
        let mut record = *record;
        if !record.is_open() {
            return Err(Refusal::new(
                Cause::NotFound,
                format!("Server {id} is gone"),
                "Start another one",
            ));
        }
        self.keep(&mut record, |server| server.job = None)?;
        Ok(record)
    }

    /// Removes the lock of its job, once the server is gone and nobody asks for it again. One that stays is only
    /// an empty file, so it never keeps a server open.
    pub(crate) fn forget_job(&self, record: &Record) {
        if let Some(job) = record.server().and_then(|server| server.job.as_ref()) {
            let _ = files::remove(&self.home.lock(job.as_str()));
        }
    }
}
