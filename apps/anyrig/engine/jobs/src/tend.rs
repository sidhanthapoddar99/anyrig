//! Looking at a job, and doing what follows from it: its output comes here, then its files, and then its server
//! ends. Every step can be done again, so a crash between any two of them loses nothing.

use anyrig_access::{JobLook, Look, Standing};
use std::collections::BTreeMap;

use anyrig_base::{steps, stop::Asked, together::together};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    job::{Came, Job, JobState},
    table,
    ways::Jobs,
};

/// From how much on a server's clock counts as wrong.
const CLOCK_OFF: i64 = 60;

/// What a look at the jobs may do.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tending {
    /// Look only at what the server says, and leave the output there for now.
    pub is_quick: bool,
}

/// How long the results may take to a bucket when all of them are here already. The server tries it five times, over
/// some minutes, and each minute of it costs money.
const RESULTS_TAKE: SignedDuration = SignedDuration::from_mins(15);

impl Jobs<'_> {
    /// Looks at every open job of this computer, and says how each one stands. One that cannot be looked at keeps
    /// its state, with the reason beside it. The jobs of one server come one after another, because its `sshd` takes
    /// only a few new connections at a time. Nobody waits for another server, or for a start that takes minutes.
    pub async fn tend_all(&self, how: Tending, asked: &Asked) -> Result<Vec<Job>, Refusal> {
        let mut by_server = BTreeMap::<_, Vec<RecordId>>::new();
        for job in table::open(&self.engine.store)?.sound {
            if job.owner == self.engine.node {
                let on = job.server.unwrap_or_else(|| job.id.clone());
                by_server.entry(on).or_default().push(job.id);
            }
        }
        let on_each = by_server.into_values().map(|ids| async move {
            let mut all = Vec::new();
            for id in ids {
                if asked.times() > 0 {
                    break;
                }
                all.push(self.tend(&id, how, asked).await?);
            }
            Ok(all)
        });
        let all = together(on_each.collect()).await;
        let all: Vec<Vec<_>> = all.into_iter().collect::<Result<_, Refusal>>()?;
        let mut all: Vec<_> = all.into_iter().flatten().collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(all)
    }

    /// Looks at one job and does what follows. When another program does that just now, it only says what is
    /// known.
    pub async fn tend(&self, id: &RecordId, how: Tending, asked: &Asked) -> Result<Job, Refusal> {
        let job = self.get(id)?;
        if !job.is_open() || job.owner != self.engine.node {
            return Ok(job);
        }
        let Some(_lock) = self.lock(id)? else {
            return Ok(job);
        };
        // What it said before the lock may be old.
        let mut job = self.get(id)?;
        if !job.is_open() {
            return Ok(job);
        }
        let done = self.tend_locked(&mut job, how, asked).await;
        job.problem = done.err();
        self.keep(&mut job)?;
        Ok(job)
    }

    async fn tend_locked(&self, job: &mut Job, how: Tending, asked: &Asked) -> Result<(), Refusal> {
        let Some(server) = job.server.clone() else {
            return self.go_on(job).await;
        };
        let record = self.server(&server)?;
        if !record.is_open() {
            return self.server_is_gone(job, &record).await;
        }
        // It never began there, and only the end of that server was left to do.
        if job.state.is_over() && job.process.is_none() {
            return self.close_unbegun(job, &record).await;
        }
        if job.is_to_stop && !job.state.is_over() {
            // A stop that broke off is brought to its end, and nothing of the job begins before that.
            self.stop_on(job, &record).await?;
            if !job.is_open() {
                return Ok(());
            }
        }
        match self.look(job, &record).await {
            Ok(()) => {}
            Err(why) => return self.no_answer(job, &record, why).await,
        }
        if job.state == JobState::Starting {
            return self.set_up(job, &record).await;
        }
        if how.is_quick {
            return Ok(());
        }
        self.bring_output(job, &record, false, asked).await?;
        if !job.state.is_over() {
            self.give_saver_again(job, &record).await?;
            return self.save_here(job, &record).await;
        }
        self.finish(job, &record, asked).await
    }

    async fn look(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        let look = self
            .host(record)
            .look_at_jobs(std::slice::from_ref(&job.id))
            .await?;
        // What the job did counts more than this line, which the next look can write too.
        let _ = self.note_notice(record, &look).await;
        let Some(seen) = look.jobs.iter().find(|one| one.id == job.id) else {
            return Err(Refusal::new(
                Cause::CannotTell,
                format!("The server says nothing about job {}", job.id),
                "Try again",
            ));
        };
        table::keep_saves(&self.engine.store, &job.id, &record.id, &seen.saves)?;
        let off = look.clock.duration_since(self.now()).as_secs();
        job.clock_off = (off.abs() > CLOCK_OFF).then_some(off);
        job.seen_at = Some(self.now());
        apply(job, seen, look.clock);
        self.count_what_it_says(job, record, &seen.saves)?;
        self.keep(job)?;
        steps::reached("job.seen");
        Ok(())
    }

    /// Writes down that the provider has announced to take the server back.
    async fn note_notice(&self, record: &Record, look: &Look) -> Result<(), Refusal> {
        let known = record.server().map(|server| server.taking.notice);
        let (Some(known), Some(at)) = (known, look.notice) else {
            return Ok(());
        };
        if known == Some(at) {
            return Ok(());
        }
        let provider = self.provider_of(record)?;
        self.engine
            .life(&*provider)
            .keep_notice(&record.id, at)
            .await
    }

    /// The server did not answer. Only its provider can say whether it is gone. Until then the job keeps its
    /// state, because a broken network ends no job.
    pub(crate) async fn no_answer(
        &self,
        job: &mut Job,
        record: &Record,
        why: Refusal,
    ) -> Result<(), Refusal> {
        // No provider can say anything of a server that is the person's own.
        if record.own_server().is_some() {
            return Err(why);
        }
        let provider = self.provider_of(record)?;
        let life = self.engine.life(&*provider);
        // Whatever it says, only the record that it closes counts.
        life.recover_one(&record.id, self.engine.answer()).await?;
        let record = self.server(&record.id)?;
        if record.is_open() {
            return Err(why);
        }
        self.server_is_gone(job, &record).await
    }

    /// The job is over: its files come here, its server ends when that was asked for, and the job closes. The
    /// server stays while something is only there, and its own end still holds.
    async fn finish(&self, job: &mut Job, record: &Record, asked: &Asked) -> Result<(), Refusal> {
        if job.is_whole {
            self.bring_files(job, record, asked).await?;
        }
        let wants_results = job.results.as_ref().is_some_and(|its| !its.are_there);
        if wants_results && self.are_results_there(job)? {
            if let Some(results) = &mut job.results {
                results.are_there = true;
            }
            self.keep(job)?;
        }
        if !job.has_all() || self.waits_for_results(job) {
            return Ok(());
        }
        if job.results.as_ref().is_some_and(|its| !its.are_there) {
            job.why =
                Some("its results are here, and they did not arrive in the bucket".to_owned());
        }
        if job.ends_server {
            self.end_server(record).await?;
            steps::reached("job.server-ended");
        }
        self.close(job).await
    }

    /// Nothing of the job is left to do. Its saves are of no use once it ended well and all of it is here. They go
    /// first, because nobody looks at a closed job again, and what is left in a bucket bills on. The saves of another
    /// one stay until the date of their bucket, for `anyrig jobs fetch`.
    pub(crate) async fn close(&self, job: &mut Job) -> Result<(), Refusal> {
        if job.state == JobState::Ended && job.exit_code == Some(0) && job.has_all() {
            self.keep(job)?;
            self.delete_saves(job).await?;
            steps::reached("job.saves-deleted");
        }
        self.no_more_saves(job).await?;
        self.count_the_last(job)?;
        job.finished_at = Some(self.now());
        self.keep(job)
    }

    /// The server sends the results by itself once the job has ended, and all of it can be here before that. A person
    /// who named a bucket for them gets them there too, while the server has a fair chance to send them.
    fn waits_for_results(&self, job: &Job) -> bool {
        let is_missing = job.results.as_ref().is_some_and(|its| !its.are_there);
        let has_ended = job.state == JobState::Ended && job.exit_code.is_some();
        // A clock that is far off gives a time outside of this, and then nobody waits.
        let since = job.ended_at.map(|at| self.now().duration_since(at));
        let is_soon = since.is_some_and(|since| since.abs() < RESULTS_TAKE);
        is_missing && has_ended && is_soon
    }

    /// Whether nothing is left but its saves. Whoever waits for the job need not wait until those are deleted.
    fn is_done_but_its_saves(&self, job: &Job) -> Result<bool, Refusal> {
        if !job.state.is_over() || !job.has_all() || self.waits_for_results(job) {
            return Ok(false);
        }
        match &job.server {
            Some(server) if job.ends_server => Ok(!self.server(server)?.is_open()),
            _ => Ok(true),
        }
    }

    /// Waits until the job is over and all of it is here, or until somebody asks to stop waiting. `meanwhile`
    /// hears of the job after each look.
    pub async fn wait(
        &self,
        id: &RecordId,
        asked: &Asked,
        mut meanwhile: impl FnMut(&Job) -> Result<(), Refusal>,
    ) -> Result<Job, Refusal> {
        loop {
            let job = self.tend(id, Tending::default(), asked).await?;
            meanwhile(&job)?;
            // Something of it will never come here, and then only the end of its server closes it.
            let is_stuck =
                job.no_room.is_some() || job.pulls.iter().any(|one| one.came == Came::Never);
            let is_done = !job.is_open()
                || (job.state.is_over() && is_stuck)
                || self.is_done_but_its_saves(&job)?;
            if is_done || asked.times() > 0 {
                return Ok(job);
            }
            let pause = if job.problem.is_some() || job.state == JobState::Waiting {
                SignedDuration::from_secs(20)
            } else {
                SignedDuration::from_secs(3)
            };
            tokio::select! {
                () = self.sleep(pause) => {}
                () = asked.reaches(1) => {}
            }
        }
    }
}

/// Takes over what the server said. Only a look that says how the job ended closes anything.
fn apply(job: &mut Job, seen: &JobLook, seen_at: Timestamp) {
    (job.out.there, job.err.there) = (seen.out, seen.err);
    if !seen.last.is_empty() {
        job.last_line.clone_from(&seen.last);
    }
    if seen.process.is_some() {
        job.process.clone_from(&seen.process);
    }
    job.started_at = job.started_at.or(seen.started_at);
    if seen.folder.is_some() {
        job.runs_in.clone_from(&seen.folder);
    }
    if job.state.is_over() {
        return;
    }
    let lost = |job: &mut Job, why: &str| {
        job.state = JobState::Lost;
        job.why = Some(why.to_owned());
    };
    match seen.standing {
        // It is written down here and nothing of it is there, so it can begin.
        Standing::Missing if job.state == JobState::Starting => {}
        Standing::Missing => lost(job, "its folder on the server is gone"),
        Standing::Running => job.state = JobState::Running,
        Standing::Ended { code, at } => {
            job.state = JobState::Ended;
            job.exit_code = Some(code);
            job.ended_at = at.or(Some(seen_at));
        }
        Standing::Rebooted => lost(job, "the server started again while it ran"),
        Standing::Nobody => lost(
            job,
            "nobody on the server wrote down how it ended, such as after its memory ran out",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    /// A command that failed and one that nobody saw are not the same, and 0 is never a guess.
    #[test]
    fn only_the_server_gives_a_job_its_code() {
        let mut job = testing::job();
        let seen = testing::look(&job, Standing::Nobody);
        apply(&mut job, &seen, Timestamp::UNIX_EPOCH);
        assert_eq!((job.state, job.exit_code), (JobState::Lost, None));
        assert!(job.why.is_some());
    }

    /// A look that comes late must not wake a job that was stopped.
    #[test]
    fn a_job_that_is_over_stays_over() {
        let mut job = testing::job();
        job.state = JobState::Stopped;
        let seen = testing::look(&job, Standing::Running);
        apply(&mut job, &seen, Timestamp::UNIX_EPOCH);
        assert_eq!(job.state, JobState::Stopped);
    }
}
