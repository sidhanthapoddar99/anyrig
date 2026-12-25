//! How a piece of work tells how far it is, and what came of it.

use std::sync::Arc;

use anyrig_lifecycle::Stop;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};

use super::{Fact, Failure, Job, Left, REMEMBERED, Shared, State, StepState, work};
use crate::form::Wrong;

/// What came of a piece of work.
pub(super) struct Finished {
    pub(super) title: String,
    pub(super) says: String,
    pub(super) facts: Vec<Fact>,
    /// The servers that it is about. A start that found its server running learns the ID only here.
    pub(super) servers: Vec<RecordId>,
}

pub(super) struct Failed {
    pub(super) wrong: Wrong,
    pub(super) left: Left,
}

/// How a piece of work tells how far it is.
pub(super) struct Handle {
    pub(super) shared: Arc<Shared>,
    pub(super) key: String,
    pub(super) stop: Arc<Stop>,
}

impl Handle {
    pub(super) fn change(&self, change: impl FnOnce(&mut Job)) {
        {
            let mut all = self.shared.lock();
            let entry = all.entries.iter_mut().find(|one| one.job.key == self.key);
            if let Some(entry) = entry {
                change(&mut entry.job);
            }
        }
        (self.shared.changed)();
    }

    /// The step at this place is the one it is at now, and all before it are done.
    pub(super) fn at(&self, place: usize) {
        self.change(|job| {
            for (at, step) in job.steps.iter_mut().enumerate() {
                step.state = match at.cmp(&place) {
                    std::cmp::Ordering::Less => StepState::Done,
                    std::cmp::Ordering::Equal => StepState::Now,
                    std::cmp::Ordering::Greater => StepState::ToDo,
                };
            }
        });
    }

    pub(super) fn finish(&self, result: Result<Finished, Failed>) {
        let servers: Vec<_> = self.stop.server().cloned().into_iter().collect();
        let now = self.shared.now();
        self.change(|job| {
            if job.servers.is_empty() {
                job.servers = servers;
            }
            job.finished_at = Some(now);
            match result {
                Ok(finished) => {
                    job.state = State::Done;
                    job.title = finished.title;
                    job.says = Some(finished.says);
                    job.facts = finished.facts;
                    job.servers = finished.servers;
                    for step in &mut job.steps {
                        step.state = StepState::Done;
                    }
                }
                Err(Failed { wrong, left }) => {
                    let was_stopped = wrong.refusal.cause == Cause::Stopped;
                    job.state = if was_stopped {
                        State::Stopped
                    } else {
                        State::Failed
                    };
                    let how = if was_stopped { "was stopped" } else { "failed" };
                    job.title = format!("{} {how}", job.title);
                    for step in &mut job.steps {
                        if step.state == StepState::Now {
                            step.state = StepState::NotDone;
                        }
                    }
                    job.failure = Some(Failure {
                        refusal: wrong.refusal,
                        field: wrong.field,
                        left,
                    });
                }
            }
        });
        let mut all = self.shared.lock();
        while all.entries.len() > REMEMBERED {
            let old = all.entries.iter();
            let Some(at) = old.clone().position(|one| !one.job.state.is_at_work()) else {
                break;
            };
            all.entries.remove(at);
        }
    }

    /// For work that ended in a way that nobody foresaw. Only its records say what is left.
    pub(super) fn broke_off(&self) -> Failed {
        let servers = {
            let all = self.shared.lock();
            let mut entries = all.entries.iter();
            let entry = entries.find(|one| one.job.key == self.key);
            entry.map(|one| one.seen().servers).unwrap_or_default()
        };
        Failed {
            wrong: Refusal::internal("anyrig itself broke off here").into(),
            left: work::may_run(servers),
        }
    }
}
