//! Beginning a job on a server, also on its second one.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::{Host, Launch, Picked, Progress, Restored, Target};
use anyrig_base::{files, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
    words::clean,
};

use crate::{
    job::{Job, JobState},
    made::Begin,
    plan::SaveTo,
    table,
    ways::Jobs,
};

impl Jobs<'_> {
    /// Writes the job down and begins it on this server. After a crash anywhere in between, the next look
    /// finishes this. A refusal says that the job did not begin and never will, unless its cause is that nobody
    /// can tell. The job is written down before anything is asked, so that such a one is found again.
    pub async fn begin(&self, record: &Record, begin: &Begin) -> Result<Job, Refusal> {
        can_hold(record, begin)?;
        let mut job = self.new_job(record, begin)?;
        let _lock = self.lock(&job.id)?;
        self.keep(&mut job)?;
        steps::reached("job.recorded");
        self.set_up(&mut job, record).await?;
        Ok(job)
    }

    /// Refuses what this server or its provider cannot do, before anything runs there.
    async fn may_begin(&self, record: &Record, job: &Job) -> Result<(), Refusal> {
        let host = self.host(record);
        host.end()?;
        let saves = job.save.as_ref().and_then(|plan| plan.bucket());
        if saves.is_some() || job.results.is_some() {
            host.can_save().await?;
        }
        self.set_aside(job, record).await
    }

    /// Everything from a job that is written down to one that runs. Every step of it can be done twice.
    pub(crate) async fn set_up(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        self.take_over(record).await?;
        match self.begin_there(job, record).await {
            Ok(()) => {
                steps::reached("job.begun");
                self.keep(job)
            }
            // The next look finds out whether it began, and begins it when it did not.
            Err(why) if may_have_begun(why.cause) => {
                job.problem = Some(why.clone());
                self.keep(job)?;
                Err(Refusal {
                    fix: format!(
                        "Look at it before you start it again: anyrig jobs show {}",
                        job.id
                    ),
                    ..why
                })
            }
            Err(why) => {
                job.state = JobState::Lost;
                job.never_began = true;
                job.why = Some(format!("It never began: {}", why.message));
                job.problem = Some(why.clone());
                // The first server is for whoever started it.
                if job.before.is_empty() {
                    self.close(job).await?;
                } else {
                    self.close_unbegun(job, record).await?;
                }
                Err(why)
            }
        }
    }

    /// Until the job is written down, a server that was rented for it ends with the program that rented it. From now on
    /// the job looks after it.
    async fn take_over(&self, record: &Record) -> Result<(), Refusal> {
        if record.server().is_none_or(|server| server.job.is_none()) {
            return Ok(());
        }
        let provider = self.provider_of(record)?;
        let life = self.engine.life(&*provider);
        life.leave_running(&record.id).await?;
        steps::reached("job.server-taken");
        Ok(())
    }

    /// Closes a job that is over and never began on this server. A server that was to end with the job, or that
    /// was rented for nothing but the job, ends first. So when that fails the job stays open, and the next look
    /// tries it again.
    pub(crate) async fn close_unbegun(
        &self,
        job: &mut Job,
        record: &Record,
    ) -> Result<(), Refusal> {
        if job.ends_server || !job.before.is_empty() {
            self.keep(job)?;
            steps::reached("job.unbegun");
            self.end_server(record).await?;
        }
        self.close(job).await
    }

    async fn begin_there(&self, job: &mut Job, record: &Record) -> Result<(), Refusal> {
        self.may_begin(record, job).await?;
        self.count_from_here(job, record).await?;
        let host = self.host(record);
        let [out, _] = self.files_on(&job.id, job.before.len());
        if let Some(folder) = out.parent() {
            files::private_folder(folder)?;
        }
        self.give_saver(job, record).await?;
        let from_here = self.bring_save_from_here(job, &host).await?;
        push_there(job, &host).await?;
        let folder = job.runs_in.clone().or_else(|| job.folder.clone());
        if !job.before.is_empty() && job.save.is_some() {
            let into = folder.as_deref().unwrap_or("~");
            let restored = match from_here {
                Some(number) => host.merge(&job.id, into, number).await?,
                None if self.saves_here(job) => Restored::Nothing,
                None => host.restore(&job.id, into).await?,
            };
            job.saved = match restored {
                Restored::Number(number) => number,
                Restored::Nothing => 0,
            };
            // The server goes on counting from there.
            job.sending.number = job.saved;
        }
        let command: Vec<OsString> = job.command.iter().map(OsString::from).collect();
        // On its second server nothing was pushed when nothing is sent, so its folder has to be named.
        let folder = folder.or_else(|| (!job.before.is_empty()).then(|| "~".to_owned()));
        let launched = host
            .launch(&Launch {
                job: &job.id,
                command: &command,
                folder: folder.as_deref().map(OsStr::new),
                saved: job.saved,
            })
            .await?;
        job.state = JobState::Running;
        job.process = Some(launched.process);
        job.started_at = job.started_at.or(Some(launched.started_at));
        job.seen_at = Some(self.now());
        job.problem = None;
        if let Some(again) = &mut job.again {
            again.tries.worked();
        }
        Ok(())
    }

    /// Puts the newest whole save of this computer onto the server, and says its number.
    async fn bring_save_from_here(
        &self,
        job: &Job,
        host: &Host<'_>,
    ) -> Result<Option<u64>, Refusal> {
        if job.before.is_empty() || !self.saves_here(job) {
            return Ok(None);
        }
        let saves = table::saves(&self.engine.store, &job.id)?;
        let Some(save) = saves
            .iter()
            .find(|save| save.place == "here" && save.is_whole())
        else {
            return Ok(None);
        };
        let from = self.save_folder(&job.id, save.number);
        let picked = Picked::of(&from)?;
        let back = Host::back(&job.id);
        let target = Target {
            folder: Some(OsStr::new(&back)),
            overwrites: true,
        };
        host.push(
            &picked,
            target,
            &Arc::new(Progress::default()),
            &Asked::default(),
        )
        .await?;
        Ok(Some(save.number))
    }

    /// Ends a server that was started for a job which never began on it.
    pub async fn end_server(&self, record: &Record) -> Result<(), Refusal> {
        let provider = self.provider_of(record)?;
        self.engine.life(&*provider).end(&record.id).await?;
        Ok(())
    }

    /// Whether this refusal leaves open that the job runs.
    pub const fn may_run(why: &Refusal) -> bool {
        may_have_begun(why.cause)
    }

    pub(crate) fn saves_here(&self, job: &Job) -> bool {
        job.save
            .as_ref()
            .is_some_and(|plan| plan.to == SaveTo::Here)
    }

    /// Where the save with this number stands here.
    pub(crate) fn save_folder(&self, job: &RecordId, number: u64) -> PathBuf {
        self.saves_folder(job).join(number.to_string())
    }

    /// Everything of a job's saves that is here.
    pub(crate) fn saves_folder(&self, job: &RecordId) -> PathBuf {
        self.engine.home.root().join("saves").join(job.as_str())
    }
}

/// Refuses a kind of machine that cannot do what this job needs.
fn can_hold(record: &Record, begin: &Begin) -> Result<(), Refusal> {
    let name = clean(&record.name);
    if record.server().is_some_and(|server| server.is_linked) {
        return Err(no_job_there(&name));
    }
    if record.own_server().is_some() && begin.ends_server {
        return Err(Refusal::new(
            Cause::Unsupported,
            format!("{name} is your own server, so anyrig never ends it"),
            "Leave --end away",
        ));
    }
    Ok(())
}

/// The refusal for a machine that ends once nobody is in contact with it, before or after it was started.
pub fn no_job_there(what: &str) -> Refusal {
    Refusal::new(
        Cause::Unsupported,
        format!(
            "{what} ends when nobody is in contact with it, so a job would end with this terminal and could not go on \
             alone"
        ),
        "Stay with the work: anyrig exec, or anyrig run. For work that goes on alone name an account of another \
         provider",
    )
}

/// Whether the job may run there although an answer never came.
const fn may_have_begun(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoConnection | Cause::ConnectionLost | Cause::CannotTell | Cause::Unreachable
    )
}

/// Brings the folder that a job was started with onto its server.
async fn push_there(job: &mut Job, host: &Host<'_>) -> Result<(), Refusal> {
    let Some(sent) = &mut job.sent else {
        return Ok(());
    };
    let picked = Picked::of(Path::new(&sent.from))?;
    let target = Target {
        folder: job.folder.as_deref().map(OsStr::new),
        overwrites: false,
    };
    let progress = Arc::new(Progress::default());
    let pushed = host
        .push(&picked, target, &progress, &Asked::default())
        .await?;
    sent.to = pushed.to;
    job.runs_in = Some(sent.to.clone());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lost answer must leave the job open, because it may run and nobody would look at it again.
    #[test]
    fn a_job_that_may_have_begun_is_never_closed() {
        for cause in Cause::ALL {
            let is_open = [
                "no-connection",
                "connection-lost",
                "cannot-tell",
                "unreachable",
            ];
            assert_eq!(may_have_begun(*cause), is_open.contains(&cause.name()));
        }
    }
}
