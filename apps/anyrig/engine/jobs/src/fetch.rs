//! The files that a job was to leave, and the saves of its work on this computer.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyrig_access::{Fetch, Progress, SaveSeen, rename_pulled};
use anyrig_base::{files, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

use crate::{
    job::{Came, Job, JobState},
    table,
    ways::Jobs,
};

/// How many whole saves stay here. The one before the newest is there for the case that the newest is of no use.
const KEEPS: usize = 2;

impl Jobs<'_> {
    /// Copies here what was asked for, each once. What is not there after a job that failed was never made. The
    /// rest stays asked for, and the next look tries again.
    pub(crate) async fn bring_files(
        &self,
        job: &mut Job,
        record: &Record,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        for number in 0..job.pulls.len() {
            if job.pulls[number].came != Came::NotYet {
                continue;
            }
            let failed = job.state != JobState::Ended || job.exit_code != Some(0);
            let (came, why) = match self.bring_one(job, number, record, asked).await {
                Ok(()) => (Came::Whole, None),
                Err(why) if why.cause == Cause::NoFolder && failed => {
                    (Came::NotThere, Some(why.message))
                }
                // Trying again would meet the same, and the files are still on the server until it ends.
                Err(why) if is_for_good(why.cause) => (Came::Never, Some(why.message)),
                Err(why) => return Err(why),
            };
            (job.pulls[number].came, job.pulls[number].why) = (came, why);
            self.keep(job)?;
        }
        Ok(())
    }

    /// Copies one of them here. It first comes under a name that nobody else uses, and that is written down before it
    /// gets its own one. So a look after a crash knows that what stands there is this copy, and nothing of the person's.
    async fn bring_one(
        &self,
        job: &mut Job,
        number: usize,
        record: &Record,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        let wanted = job.pulls[number].clone();
        let to = Path::new(&wanted.to);
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let first = to.with_file_name(format!(".{name}.{}.anyrig", job.id));
        let is_there = || first.symlink_metadata().is_ok();
        if !wanted.is_here {
            let from = in_folder(job.runs_in.as_deref(), &wanted.from);
            let fetch = |to| Fetch {
                from: OsStr::new(&from),
                to: Some(to),
                is_save: false,
            };
            // Whether its own name is free, before anything comes.
            fetch(to).place()?;
            // A pull is there whole or not at all.
            if !is_there() {
                let progress = Arc::new(Progress::default());
                let host = self.host(record);
                host.pull(fetch(&first), &progress, asked).await?;
            }
            job.pulls[number].is_here = true;
            self.keep(job)?;
            steps::reached("job.file-here");
        }
        if is_there()
            && let Err(why) = rename_pulled(&first, to)
        {
            // Somebody took its name meanwhile. It is still on the server.
            let _ = fs::remove_dir_all(&first).or_else(|_| fs::remove_file(&first));
            return Err(why);
        }
        steps::reached("job.file-named");
        Ok(())
    }

    /// Copies the work of a running job here, when the last whole save is old enough. It only happens while
    /// this computer is on, and that is what a person was told.
    pub(crate) async fn save_here(&self, job: &Job, record: &Record) -> Result<(), Refusal> {
        let Some(plan) = job.save.as_ref().filter(|_| self.saves_here(job)) else {
            return Ok(());
        };
        let saves = table::saves(&self.engine.store, &job.id)?;
        let last = saves.iter().find(|save| save.place == "here");
        let since = last.map_or(job.created_at, |save| save.made_at);
        let is_taken_back = record
            .server()
            .and_then(|server| server.taking.notice)
            .is_some_and(|_| {
                last.is_none_or(|save| {
                    save.server == record.id.as_str()
                        && self.now().duration_since(save.made_at)
                            > jiff::SignedDuration::from_secs(20)
                })
            });
        if !is_taken_back && self.now().duration_since(since) < plan.every {
            return Ok(());
        }
        let number = saves.iter().map(|save| save.number).max().unwrap_or(0) + 1;
        let to = self.save_folder(&job.id, number);
        self.place_for_saves(&job.id)?;
        // A program that stopped halfway has left it, and no line names it as a save.
        remove(&to)?;
        files::private_folder(&to)?;
        let came = self
            .copy_here(job, record, &plan.paths, &to, plan.most_bytes)
            .await;
        let (bytes, state) = match &came {
            Ok(bytes) => (*bytes, "whole".to_owned()),
            Err(why) => (0, why.message.clone()),
        };
        if came.is_err() {
            remove(&to)?;
        }
        let save = SaveSeen {
            number,
            place: "here".to_owned(),
            made_at: self.now(),
            bytes,
            state,
        };
        table::keep_saves(&self.engine.store, &job.id, &record.id, &[save])?;
        for old in table::saves(&self.engine.store, &job.id)?
            .iter()
            .filter(|save| save.place == "here" && save.is_whole())
            .skip(KEEPS)
        {
            remove(&self.save_folder(&job.id, old.number))?;
        }
        came.map(drop)
    }

    /// Makes the folder for the saves of this job, which nobody else can open.
    pub(crate) fn place_for_saves(&self, job: &RecordId) -> Result<PathBuf, Refusal> {
        let folder = self.saves_folder(job);
        files::private_folder(folder.parent().unwrap_or(&folder))?;
        files::private_folder(&folder)?;
        Ok(folder)
    }

    async fn copy_here(
        &self,
        job: &Job,
        record: &Record,
        paths: &[String],
        to: &Path,
        most: u64,
    ) -> Result<u64, Refusal> {
        let mut bytes = 0;
        for path in paths {
            let target = if path == "." {
                to.to_owned()
            } else {
                to.join(path)
            };
            if let Some(parent) = target.parent().filter(|parent| *parent != to) {
                files::private_folder(parent)?;
            }
            if path == "." {
                remove(to)?;
            }
            let from = in_folder(job.runs_in.as_deref(), path);
            let fetch = Fetch {
                from: OsStr::new(&from),
                to: Some(&target),
                is_save: true,
            };
            let progress = Arc::new(Progress::default());
            match self
                .host(record)
                .pull(fetch, &progress, &Asked::default())
                .await
            {
                Ok(pulled) => bytes += pulled.bytes,
                // Work that is not made yet is no error.
                Err(why) if why.cause == Cause::NoFolder => {}
                Err(why) => return Err(why),
            }
            if bytes > most {
                return Err(Refusal::new(
                    Cause::CapReached,
                    "it is larger than --save-most",
                    "Allow more with --save-most, or save fewer files",
                ));
            }
        }
        Ok(bytes)
    }
}

/// A path without `/` or `~` in front lies in the job's own folder, and not in the one of a later push.
pub(crate) fn in_folder(folder: Option<&str>, path: &str) -> String {
    match folder {
        Some(folder) if !path.starts_with(['/', '~']) => {
            format!("{}/{path}", folder.trim_end_matches('/'))
        }
        _ => path.to_owned(),
    }
}

/// Deletes a folder of anyrig's own.
pub(crate) fn remove(folder: &Path) -> Result<(), Refusal> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(files::refusal(folder, "deleted", &e))
        }
        _ => Ok(()),
    }
}

const fn is_for_good(cause: Cause) -> bool {
    matches!(
        cause,
        Cause::NoFolder | Cause::InTheWay | Cause::UnsafeCopy | Cause::Usage
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_a_job_lies_in_its_own_folder() {
        assert_eq!(
            in_folder(Some("/home/a/work/x/"), "out"),
            "/home/a/work/x/out"
        );
        assert_eq!(in_folder(Some("/home/a/work/x"), "/tmp/out"), "/tmp/out");
        assert_eq!(in_folder(Some("/home/a"), "~/out"), "~/out");
        assert_eq!(in_folder(None, "out"), "out");
    }
}
