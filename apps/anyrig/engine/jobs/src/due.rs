//! When a job has to be looked at again, for the background service.

use anyrig_types::{cause::Refusal, id::RecordId};
use jiff::{SignedDuration, Timestamp};

use crate::{
    job::{Job, JobState},
    plan::SaveTo,
    table,
    ways::Jobs,
};

/// An open job, for whoever looks at it again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub id: RecordId,
    /// It has no server, and the next one is asked for no sooner than this.
    pub next_try: Option<Timestamp>,
    /// Its work is saved on this computer that often, and only a look does it.
    pub saves: Option<SignedDuration>,
}

impl Due {
    fn of(job: &Job) -> Self {
        let next = job.again.as_ref().and_then(|again| again.tries.next_try);
        let plan = job.save.as_ref().filter(|plan| plan.to == SaveTo::Here);
        Self {
            id: job.id.clone(),
            next_try: next.filter(|_| job.state == JobState::Waiting),
            saves: plan.map(|plan| plan.every),
        }
    }
}

impl Jobs<'_> {
    /// The open jobs of this computer. One that cannot be read is left out, because nobody can do anything for it.
    pub fn due(&self) -> Result<Vec<Due>, Refusal> {
        let open = table::open(&self.engine.store)?.sound;
        let ours = open.iter().filter(|job| job.owner == self.engine.node);
        Ok(ours.map(Due::of).collect())
    }

    /// Wakes the background service while a job is open, also one that has no server right now.
    pub fn watch(&self) {
        if self.due().is_ok_and(|due| !due.is_empty()) {
            self.engine.wake();
        }
    }
}
