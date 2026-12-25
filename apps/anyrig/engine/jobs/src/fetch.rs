//! The files that a job was to leave, and the saves of its work on this computer.

use std::{ffi::OsStr, fs, path::Path, sync::Arc};

use anyrig_access::{Fetch, Progress, SaveSeen};
use anyrig_base::{files, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::Record,
};

use crate::{
    job::{Came, Job, JobState},
    table,
    ways::Jobs,
};

/// How many whole saves stay here. The one before the newest is there for the case that the newest is of no use.
const KEEPS: usize = 2;

impl Jobs {
    /// Copies here what was asked for, each once. What is not there after a job that failed was never made. The
    /// rest stays asked for, and the next look tries again.
    pub(crate) async fn bring_files(
        &self,
        job: &mut Job,
        record: &Record,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        for number in 0..job.pulls.len() {
            let wanted = job.pulls[number].clone();
            if wanted.came != Came::NotYet {
                continue;
            }
            let from = in_folder(job.runs_in.as_deref(), &wanted.from);
            let fetch = Fetch {
                from: OsStr::new(&from),
                to: Some(Path::new(&wanted.to)),
                is_save: false,
            };
            let progress = Arc::new(Progress::default());
            let pulled = self.host(record).pull(fetch, &progress, asked).await;
            let failed = job.state != JobState::Ended || job.exit_code != Some(0);
            let (came, why) = match pulled {
                Ok(_) => (Came::Whole, None),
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

    /// Copies the work of a running job here, when the last whole save is old enough. It only happens while
    /// this computer is on, and that is what a person was told.
    pub(crate) async fn save_here(&self, job: &Job, record: &Record) -> Result<(), Refusal> {
        let Some(plan) = job.save.as_ref().filter(|_| self.saves_here(job)) else {
            return Ok(());
        };
        let saves = table::saves(&self.store, &job.id)?;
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
        files::private_folder(&self.home.root().join("saves"))?;
        files::private_folder(to.parent().unwrap_or(&to))?;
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
        table::keep_saves(&self.store, &job.id, &record.id, &[save])?;
        for old in table::saves(&self.store, &job.id)?
            .iter()
            .filter(|save| save.place == "here" && save.is_whole())
            .skip(KEEPS)
        {
            remove(&self.save_folder(&job.id, old.number))?;
        }
        came.map(drop)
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
