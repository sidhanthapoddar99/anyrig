//! Bringing a save of a job here for a person who asks for it. A job that goes on by itself needs none of this.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyrig_access::{Carrier, LeftOut, Opened, Progress, SavePlace, object, open_save};
use anyrig_actions::kept::copy::out_of_bucket;
use anyrig_base::{files, lock::Lock, steps, stop::Asked};
use anyrig_storage::{Copying, Tell, Traffic, place_of};
use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::task::spawn_blocking;

use crate::{
    fetch,
    job::Job,
    plan::{InBucket, SavePlan},
    table::{self, Save},
    ways::Jobs,
};

/// Which of the things that a job has saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The newest whole save of its work.
    Newest,
    /// The save with this number.
    Number(u64),
    /// What it gave in the end, with its output.
    Results,
}

/// A save that is in a folder of the person now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FetchedSave {
    pub job: String,
    pub number: u64,
    /// The real path of the new folder.
    pub to: String,
    pub files: u64,
    pub bytes: u64,
    /// What it held and is not here, by the rules of every copy.
    pub left_out: Vec<String>,
}

impl Jobs<'_> {
    /// Brings one of them into the new folder `to`. It gets its name only when all of it is there.
    pub async fn fetch_save(
        &self,
        job: &Job,
        which: Which,
        to: &Path,
        asked: &Asked,
        tell: Tell<'_>,
    ) -> Result<FetchedSave, Refusal> {
        let to = new_place(to)?;
        let _lock = Lock::take_or_refuse(
            &self.engine.home.lock(&format!("job-{}-fetch", job.id)),
            "bringing a save of this job here",
        )?;
        let saves = table::saves(&self.engine.store, &job.id)?;
        let is_meant = |save: &&Save| match which {
            Which::Newest => save.is_whole(),
            Which::Number(number) => save.number == number && save.is_whole(),
            Which::Results => false,
        };
        let beside = beside(&to, job)?;
        // One that a stopped program left.
        fetch::remove(&beside)?;
        let here = saves.iter().filter(|save| save.place == "here");
        let done = match here.clone().find(is_meant) {
            Some(save) => {
                let from = self.save_folder(&job.id, save.number);
                copied(&from, &beside).map(|(files, bytes)| Opened {
                    number: save.number,
                    files,
                    bytes,
                    left_out: Vec::new(),
                })
            }
            None => {
                self.open_from_bucket(job, which, &beside, asked, tell)
                    .await
            }
        };
        if done.is_err() {
            fetch::remove(&beside)?;
        }
        let opened = done?;
        steps::reached("job.save-fetched");
        fs::rename(&beside, &to).map_err(|e| files::refusal(&to, "made", &e))?;
        Ok(FetchedSave {
            job: job.id.to_string(),
            number: opened.number,
            to: to.display().to_string(),
            files: opened.files,
            bytes: opened.bytes,
            left_out: opened.left_out.iter().map(shown).collect(),
        })
    }

    /// The newest save there that is whole, or the one before it when a newer one is just being written.
    async fn open_from_bucket(
        &self,
        job: &Job,
        which: Which,
        beside: &Path,
        asked: &Asked,
        tell: Tell<'_>,
    ) -> Result<Opened, Refusal> {
        let bucket = match which {
            Which::Results => job.results.as_ref().map(|its| &its.bucket),
            _ => job.save.as_ref().and_then(SavePlan::bucket),
        };
        let bucket = bucket.ok_or_else(|| none(job, which))?;
        let places = self.places_in(job, bucket, which).await?;
        let mut last = none(job, which);
        for place in places {
            match self
                .open_place(job, bucket, place, beside, (asked, tell))
                .await
            {
                Ok(opened) => match which {
                    Which::Number(number) if number != opened.number => fetch::remove(beside)?,
                    _ => return Ok(opened),
                },
                Err(why) if why.cause == Cause::CopyBroken => last = why,
                Err(why) => return Err(why),
            }
        }
        Err(last)
    }

    /// The places that hold a mark, by the bucket's own list, the newest first.
    async fn places_in(
        &self,
        job: &Job,
        bucket: &InBucket,
        which: Which,
    ) -> Result<Vec<SavePlace>, Refusal> {
        let (record, provider) = self.surely_opened(&bucket.id)?;
        let all = self.engine.keeping(&*provider);
        let all = all.saves_of(&record, &job.id).await?;
        let wanted: &[SavePlace] = match which {
            Which::Results => &[SavePlace::Results],
            _ => &[SavePlace::A, SavePlace::B],
        };
        let marks = wanted.iter().filter_map(|place| {
            let mark = format!("{}/{}", place.name(), object(None));
            let mark = all.iter().find(|one| one.key == mark)?;
            Some((mark.changed_at, *place))
        });
        let mut marks: Vec<_> = marks.collect();
        marks.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        Ok(marks.into_iter().map(|(_, place)| place).collect())
    }

    async fn open_place(
        &self,
        job: &Job,
        bucket: &InBucket,
        place: SavePlace,
        beside: &Path,
        (asked, tell): (&Asked, Tell<'_>),
    ) -> Result<Opened, Refusal> {
        let (record, provider) = self.surely_opened(&bucket.id)?;
        let pieces = self.place_for_saves(&job.id)?.join("fetched");
        fetch::remove(&pieces)?;
        let copying = Copying {
            bucket: &record,
            prefix: format!("{}{}", place_of(&job.id), place.name()),
            carrier: Carrier::Here,
            server: None,
            path: pieces.clone(),
            replace: false,
            traffic: Traffic {
                from_bucket: out_of_bucket(self.engine, &record, None).await?,
                ..Traffic::default()
            },
            asked,
            tell,
        };
        self.engine.keeping(&*provider).fetch(&copying).await?;
        let opened = opened(&pieces, beside, asked).await;
        fetch::remove(&pieces)?;
        opened
    }
}

/// Unpacks on a thread of its own, because a save can be large.
async fn opened(pieces: &Path, beside: &Path, asked: &Asked) -> Result<Opened, Refusal> {
    let stop = Arc::new(AtomicBool::new(false));
    let (from, to, told) = (pieces.to_owned(), beside.to_owned(), stop.clone());
    let mut work = spawn_blocking(move || open_save(&from, &to, &Progress::default(), &told));
    let done = tokio::select! {
        done = &mut work => done,
        () = asked.reaches(1) => {
            stop.store(true, Ordering::Relaxed);
            work.await
        }
    };
    let done = done.map_err(|e| Refusal::internal(format!("The save could not be read: {e}")))?;
    if asked.times() > 0 {
        return Err(Refusal::new(
            Cause::Stopped,
            "It was told to stop, and nothing of the save is kept",
            "Ask again when you need it",
        ));
    }
    done
}

fn none(job: &Job, which: Which) -> Refusal {
    let what = match which {
        Which::Newest => "no whole save".to_owned(),
        Which::Number(number) => format!("no whole save with the number {number}"),
        Which::Results => "no results in a bucket".to_owned(),
    };
    Refusal::new(
        Cause::NotFound,
        format!("Job {} has {what}", job.id),
        format!("See what there is: anyrig jobs saves {}", job.id),
    )
}

/// The real path of a folder that is not there yet.
fn new_place(to: &Path) -> Result<PathBuf, Refusal> {
    let wrong = |why: String| Refusal::new(Cause::Usage, why, "Name a new folder with --into");
    if to.symlink_metadata().is_ok() {
        return Err(Refusal::new(
            Cause::InTheWay,
            format!(
                "{} is there already, and nothing is written over",
                to.display()
            ),
            "Name a new folder with --into",
        ));
    }
    let name = to.file_name();
    let name = name.ok_or_else(|| wrong(format!("{} names no new folder", to.display())))?;
    let parent = to.parent().filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or(Path::new("."));
    let real = parent.canonicalize();
    let real = real.map_err(|e| wrong(format!("{} cannot be used: {e}", parent.display())))?;
    Ok(real.join(name))
}

/// A new folder beside the place, so that giving it its name is one step on the same disk.
fn beside(to: &Path, job: &Job) -> Result<PathBuf, Refusal> {
    let name = to.file_name().and_then(|name| name.to_str());
    let name = name.ok_or_else(|| {
        Refusal::new(
            Cause::Usage,
            format!("{} has a name that is no text", to.display()),
            "Name another folder with --into",
        )
    })?;
    Ok(to.with_file_name(format!(".{name}.{}.anyrig", job.id)))
}

fn shown(one: &LeftOut) -> String {
    clean(&one.path)
}

/// Copies a folder of this computer with everything in it, and says how many files and bytes that were. A link stays a
/// link and is never followed.
fn copied(from: &Path, to: &Path) -> Result<(u64, u64), Refusal> {
    let cannot = |path: &Path| {
        let path = path.to_owned();
        move |e: io::Error| files::refusal(&path, "copied", &e)
    };
    fs::create_dir(to).map_err(cannot(to))?;
    let (mut files, mut bytes) = (0, 0);
    for entry in fs::read_dir(from).map_err(cannot(from))? {
        let entry = entry.map_err(cannot(from))?;
        let (path, new) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(cannot(&path))?;
        if kind.is_dir() {
            let below = copied(&path, &new)?;
            (files, bytes) = (files + below.0, bytes + below.1);
        } else if kind.is_symlink() {
            let target = fs::read_link(&path).map_err(cannot(&path))?;
            std::os::unix::fs::symlink(target, &new).map_err(cannot(&new))?;
            files += 1;
        } else {
            bytes += fs::copy(&path, &new).map_err(cannot(&path))?;
            files += 1;
        }
    }
    Ok((files, bytes))
}
