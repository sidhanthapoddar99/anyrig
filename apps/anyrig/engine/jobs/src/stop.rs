//! Stopping a job with everything that it started.

use std::time::Duration;

use anyrig_access::StoppedJob;
use anyrig_base::{lock::Lock, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::clean,
};

use crate::{
    job::{Job, JobState},
    tend::Tending,
    ways::Jobs,
};

/// How long a stop waits for a look that is under way.
const WAIT: Duration = Duration::from_secs(5 * 60);

impl Jobs<'_> {
    /// Ends every process of the job, and it never begins again. Its server stays, unless it was to end with the
    /// job. A process that is left, or that nobody can see, is a refusal, because it may still work. Also then no
    /// other server starts for the job.
    pub async fn stop(&self, id: &RecordId, asked: &Asked) -> Result<Job, Refusal> {
        let mut job = self.get(id)?;
        if job.owner != self.engine.node {
            return Err(Refusal::new(
                Cause::NotOurs,
                format!("Job {id} belongs to another computer"),
                "Stop it on that computer",
            ));
        }
        if job.state.is_over() {
            return Ok(job);
        }
        let Some(lock) = self.lock_for_a_stop(id, asked).await? else {
            return Err(Refusal::new(
                Cause::Busy,
                format!("Another anyrig is just looking at job {id}"),
                "It may be starting the next server. Try again in a minute",
            ));
        };
        job = self.get(id)?;
        if job.state.is_over() {
            return Ok(job);
        }
        // Before anything is asked, so that it holds whatever comes of the rest.
        job.is_to_stop = true;
        self.keep(&mut job)?;
        steps::reached("job.stop-asked");
        let stopped = match job.server.clone() {
            None => self.stop_between(&mut job).await,
            Some(server) => {
                let record = self.server(&server)?;
                self.stop_on(&mut job, &record).await
            }
        };
        if let Err(why) = stopped {
            job.problem = Some(why.clone());
            self.keep(&mut job)?;
            return Err(why);
        }
        steps::reached("job.stopped");
        if !job.is_open() {
            return Ok(job);
        }
        drop(lock);
        self.tend(id, Tending::default(), asked).await
    }

    /// Whoever looks at the job is done in a moment, or in some minutes when they start its next server. A person who
    /// wants it stopped waits for that, because the other one would begin the job there.
    async fn lock_for_a_stop(&self, id: &RecordId, asked: &Asked) -> Result<Option<Lock>, Refusal> {
        let path = self.engine.home.lock(&format!("job-{id}"));
        tokio::select! {
            lock = Lock::wait_for(&path, WAIT) => lock,
            () = asked.reaches(1) => Ok(None),
        }
    }

    /// Stops a job that waits for its next server. Nothing of it runs. A server that was asked for meanwhile is
    /// for nobody else, so it ends, and only then the job closes.
    pub(crate) async fn stop_between(&self, job: &mut Job) -> Result<(), Refusal> {
        for record in self.asked_for(job)?.iter().filter(|one| one.is_open()) {
            self.end_server(record).await?;
        }
        self.count_next(job)?;
        job.state = JobState::Stopped;
        job.why = Some("it was stopped between two servers".to_owned());
        self.close(job).await
    }

    /// Doing it twice does it once.
    pub(crate) async fn stop_on(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        if !record.is_open() {
            return self.server_is_gone(job, record).await;
        }
        let host = self.host(record);
        if job.process.is_none() {
            match host.look_at_jobs(std::slice::from_ref(&job.id)).await {
                Ok(look) => job.process = look.jobs.into_iter().next().and_then(|one| one.process),
                Err(why) => return self.no_answer(job, record, why).await,
            }
        }
        // It never began there, so there is nothing to end and nothing to bring here.
        let Some(process) = job.process.clone() else {
            job.state = JobState::Stopped;
            job.never_began = true;
            job.why = Some("it was stopped before it began".to_owned());
            return self.close_unbegun(job, record).await;
        };
        let left = match host.stop_job(&process, &job.id).await {
            Ok(StoppedJob::AllGone) => None,
            Ok(StoppedJob::Left(what)) => Some(Refusal::new(
                Cause::CannotTell,
                format!("The job may still run on {}: {what}", clean(&record.name)),
                format!(
                    "No other server starts for it. Try again, or end this one: anyrig down {}",
                    record.id
                ),
            )),
            Err(why) => Some(why),
        };
        // Its provider may know that the server is gone, and the job with it.
        if let Some(why) = left {
            return self.no_answer(job, record, why).await;
        }
        job.state = JobState::Stopped;
        job.ended_at = Some(self.now());
        job.why = Some("it was stopped".to_owned());
        self.keep(job)
    }
}
