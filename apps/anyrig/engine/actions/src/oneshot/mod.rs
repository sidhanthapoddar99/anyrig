//! A job: a server that is started for one command, gets the files that it needs, gives back what came of it,
//! and is ended.
//!
//! - The server is ended whatever happens, also when the command fails or somebody stops the job. When this
//!   program is killed, the next recovery ends it, in the background service or in the next command, because nobody holds the job's lock any more.
//! - The results come back before the end, also those of a command that failed.
//! - Results that cannot be brought back are the one reason to leave the server up. They were paid for and
//!   are lost with it, and the money until its own end was agreed to and is set aside. So it stays until that
//!   end, belongs to no job any more, and the refusal says how to fetch them and how to end it.

mod said;
#[cfg(test)]
mod tests;

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyrig_access::{
    Ends, Fetch, Host, NotRun, Picked, Progress, Pulled, Pushed, Ran, Target, Wanted,
};
use anyrig_base::{random, steps, stop::Asked};
use anyrig_lifecycle::AtWork;
use anyrig_provider_contract::Provider;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::{Body, Record},
};
use jiff::Timestamp;

use self::said::{Lost, Story};
use crate::{Engine, find};

/// How long to wait before a pull or an end that failed is tried again. A short break of the network is over by
/// then.
const AGAIN: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(4)];

/// Said to whoever stops a job, before its server is ended.
pub const STOPPING: &str = "stopping. The server is ended, with everything that is still on it. Press Ctrl+C \
                            again to stop at once";

/// What a job does with its server.
#[derive(Debug)]
pub struct Work {
    /// What goes to the server first. The command then runs in that folder.
    pub push: Option<Picked>,
    pub command: Vec<OsString>,
    /// The folder on the server, when it is another one.
    pub folder: Option<OsString>,
    /// Whether to keep what the server does while the command runs, once a second.
    pub samples: bool,
    pub pulls: Vec<Wish>,
    /// Leaves the server up until its own end, whatever comes of the command.
    pub keeps: bool,
}

/// Something on the server that comes back once the command has ended.
#[derive(Debug)]
pub struct Wish {
    pub from: OsString,
    /// The real path here, which is free.
    pub to: PathBuf,
}

/// How far a job is.
#[derive(Debug)]
pub enum Stage<'s> {
    Pushing(&'s Arc<Progress>),
    Running,
    Pulling(&'s OsStr, &'s Arc<Progress>),
    /// What a person should know of the way to the server.
    News(&'s str),
    /// Something failed for this reason, and is tried again.
    Again(&'s Refusal),
    Ending,
}

/// A job at work on the server that was started for it.
pub struct OneShot<'j> {
    pub engine: &'j Engine,
    pub provider: &'j dyn Provider,
    pub work: &'j Work,
    /// Tells it to stop.
    pub asked: &'j Asked,
    pub hears: &'j dyn Fn(Stage<'_>),
}

/// A job whose command ended by itself, whatever its code.
#[derive(Debug)]
pub struct Finished {
    /// The server as its record stands now.
    pub server: Record,
    pub pushed: Option<Pushed>,
    pub ran: Ran,
    pub pulled: Vec<Pulled>,
    /// What a command that failed had not made, so that there was nothing to bring back.
    pub not_there: Vec<String>,
    /// What the server cost. Nothing while it still runs, or when that cannot be told.
    pub cost: Option<Usd>,
}

/// What came of the work, before the server ends.
#[derive(Default)]
struct Got {
    pushed: Option<Pushed>,
    ran: Option<Ran>,
    /// Why there is no code of the command.
    not: Option<NotRun>,
    pulled: Vec<Pulled>,
    not_there: Vec<String>,
    /// What is on the server and could not be brought back.
    lost: Vec<Lost>,
}

impl Work {
    /// What comes back lands in the folder `into` here, under the name that it has on the server. Everything
    /// that can be wrong about that is said now, because later it would cost the results.
    pub fn wishes(pulls: &[OsString], into: Option<&Path>) -> Result<Vec<Wish>, Refusal> {
        let mut wishes: Vec<Wish> = Vec::new();
        for from in pulls {
            let name = Path::new(from).file_name().filter(|name| *name != "~");
            let to = into.zip(name).map(|(into, name)| into.join(name));
            let fetch = Fetch {
                from,
                to: to.as_deref(),
                is_save: false,
            };
            let to = fetch.place()?;
            if let Some(other) = wishes.iter().find(|one| one.to == to) {
                return Err(Refusal::new(
                    Cause::Usage,
                    format!(
                        "{} and {} have the same name here",
                        other.from.display(),
                        from.display()
                    ),
                    "Pull the folder that holds both, or give one of them another name on the server",
                ));
            }
            wishes.push(Wish {
                from: from.clone(),
                to,
            });
        }
        Ok(wishes)
    }
}

/// The hold of a new job. The server's request names it.
pub fn begin(engine: &Engine) -> Result<AtWork, Refusal> {
    AtWork::begin(&engine.home, random::record_id(engine.now())?)
}

/// Lets go of the job once its program is about to end. While an open server still names it, its file stays for
/// whoever looks: the lock is free from now on, and so that server is ended.
pub fn is_over(engine: &Engine, job: AtWork) {
    let its = |record: &Record| {
        record
            .server()
            .is_some_and(|its| its.job.as_ref() == Some(&job.id))
    };
    // When nobody can tell, the file stays too. It is empty and does no harm.
    let is_done = engine
        .store
        .list(true)
        .is_ok_and(|open| !open.sound.iter().any(its));
    if is_done {
        let _ = job.is_done(&engine.home);
    }
}

impl OneShot<'_> {
    /// Does the work on this server, and ends it. What it gives back is only true of a job whose server is
    /// gone, or stays because that was asked for.
    pub async fn finish(&self, id: &RecordId, ends: Ends) -> Result<Finished, Refusal> {
        let got = self.all(id, ends).await;
        steps::reached("job.pulled");
        let is_told = self.asked.times() > 0;
        let stays = self.work.keeps || (!got.lost.is_empty() && !is_told && self.is_up(id));
        let ended = if stays {
            Ok(())
        } else {
            (self.hears)(Stage::Ending);
            steps::reached("job.ending");
            self.end(id).await
        };
        let server = find::one(self.engine, id.as_str())?.on_record(self.engine)?;
        let story = Story {
            engine: self.engine,
            server: &server,
            got: &got,
            stays,
        };
        if let Err(why) = ended {
            return Err(story.not_ended(&why));
        }
        if stays && !got.lost.is_empty() && !is_told {
            // Until now a recovery would have ended it, unless it was to be kept from the beginning.
            let left = if self.work.keeps {
                None
            } else {
                self.engine
                    .life(self.provider)
                    .leave_running(id)
                    .await
                    .err()
            };
            return Err(story.left_up(left));
        }
        if got.ran.is_none() || !got.lost.is_empty() {
            return Err(story.failed());
        }
        let cost = self.cost(&server)?;
        let Some(ran) = got.ran else {
            return Err(Refusal::internal("The command gave no code"));
        };
        Ok(Finished {
            server,
            pushed: got.pushed,
            ran,
            pulled: got.pulled,
            not_there: got.not_there,
            cost,
        })
    }

    /// The push, the command and what comes back.
    async fn all(&self, id: &RecordId, ends: Ends) -> Got {
        let mut got = Got::default();
        steps::reached("job.started");
        if let Err(mut not) = self.push_and_run(id, ends, &mut got).await {
            let has_run = not.printed.is_some();
            if let Ok(record) = self.record(id) {
                not.why = self.engine.or_taken_back(&record, not.why).await;
            }
            // Nothing can come back from a server that its provider took.
            let is_gone = not.why.cause == Cause::TakenBack;
            if is_gone {
                not.happened.clone_from(&not.why.message);
            }
            got.not = Some(not);
            if is_gone || !has_run {
                return got;
            }
        }
        steps::reached("job.ran");
        for wish in &self.work.pulls {
            if self.asked.times() == 0 {
                self.pull(id, wish, &mut got).await;
                continue;
            }
            got.lost.push(Lost {
                from: wish.from.clone(),
                why: Refusal::new(
                    Cause::Stopped,
                    "It was told to stop before",
                    "Ask again when you need it",
                ),
            });
        }
        got
    }

    async fn push_and_run(&self, id: &RecordId, ends: Ends, got: &mut Got) -> Result<(), NotRun> {
        if let Some(picked) = &self.work.push {
            let progress = Arc::new(Progress::default());
            (self.hears)(Stage::Pushing(&progress));
            let record = self.server_now(id).await?;
            let host = self.engine.host(&record);
            let pushed = host.push(picked, Target::default(), &progress, self.asked);
            got.pushed = Some(pushed.await?);
            self.tells_news(&host);
        }
        steps::reached("job.pushed");
        (self.hears)(Stage::Running);
        let record = self.server_now(id).await?;
        let wanted = Wanted {
            command: &self.work.command,
            folder: self.work.folder.as_deref(),
            samples: self.work.samples,
            limit: None,
            container: None,
        };
        let host = self.engine.host(&record);
        got.ran = Some(host.run_or_say(&wanted, ends, self.asked).await?);
        self.tells_news(&host);
        Ok(())
    }

    /// Brings one thing back, or writes down why it is still there.
    async fn pull(&self, id: &RecordId, wish: &Wish, got: &mut Got) {
        let mut pauses = AGAIN.iter();
        let why = loop {
            let progress = Arc::new(Progress::default());
            (self.hears)(Stage::Pulling(&wish.from, &progress));
            let why = match self.fetch(id, wish, &progress).await {
                Ok(pulled) => {
                    got.pulled.push(pulled);
                    return;
                }
                Err(why) => why,
            };
            let is_well = got.ran.as_ref().is_some_and(|ran| ran.exit_code == 0);
            if why.cause == Cause::NoFolder && !is_well {
                // What failed had not come to it. After a command that went well it is a surprise, such as a
                // path that was mistyped, and then the results are somewhere else on the server.
                got.not_there.push(wish.from.to_string_lossy().into_owned());
                return;
            }
            let is_final = matches!(
                why.cause,
                Cause::Stopped | Cause::NoFolder | Cause::InTheWay | Cause::Usage
            );
            let Some(pause) = pauses.next().filter(|_| !is_final) else {
                break why;
            };
            (self.hears)(Stage::Again(&why));
            tokio::select! {
                () = tokio::time::sleep(*pause) => {}
                () = self.asked.reaches(1) => break why,
            }
        };
        got.lost.push(Lost {
            from: wish.from.clone(),
            why,
        });
    }

    async fn fetch(
        &self,
        id: &RecordId,
        wish: &Wish,
        progress: &Arc<Progress>,
    ) -> Result<Pulled, Refusal> {
        let record = self.server_now(id).await?;
        let fetch = Fetch {
            from: &wish.from,
            to: Some(&wish.to),
            is_save: false,
        };
        let host = self.engine.host(&record);
        let pulled = host.pull(fetch, progress, self.asked).await?;
        self.tells_news(&host);
        Ok(pulled)
    }

    fn tells_news(&self, host: &Host<'_>) {
        if let Some(news) = host.news() {
            (self.hears)(Stage::News(&news));
        }
    }

    /// The record before work on its server, whose address is asked for again where it can change: a command can
    /// run for hours. Without an answer the one from before stays, because it may still be right.
    async fn server_now(&self, id: &RecordId) -> Result<Record, Refusal> {
        let record = self.record(id)?;
        let provider_id = record.server().and_then(|its| its.provider_id.as_ref());
        if let Some(provider_id) = provider_id {
            let life = self.engine.life(self.provider);
            let _ = life.find_again(id, provider_id).await;
        }
        Ok(record)
    }

    /// The record as it stands now, because somebody may have moved the end meanwhile.
    fn record(&self, id: &RecordId) -> Result<Record, Refusal> {
        find::one(self.engine, id.as_str())?.on_record(self.engine)
    }

    /// Whether results can still be fetched from it later.
    fn is_up(&self, id: &RecordId) -> bool {
        self.record(id).is_ok_and(|record| {
            let end = record.server().and_then(|server| server.proved_end);
            record.is_open() && end.is_some_and(|end| end > self.engine.now())
        })
    }

    async fn end(&self, id: &RecordId) -> Result<(), Refusal> {
        let life = self.engine.life(self.provider);
        let mut pauses = AGAIN.iter();
        loop {
            let Err(why) = life.end(id).await else {
                return Ok(());
            };
            let Some(pause) = pauses.next() else {
                return Err(why);
            };
            (self.hears)(Stage::Again(&why));
            tokio::time::sleep(*pause).await;
        }
    }

    /// What was written down when the server was gone.
    fn cost(&self, server: &Record) -> Result<Option<Usd>, Refusal> {
        if server.is_open() {
            return Ok(None);
        }
        let all = self.engine.store.list(false)?.sound;
        let mut spent = all.iter().filter_map(|record| match &record.body {
            Body::Reservation(its) if its.server == server.id => its.spent,
            _ => None,
        });
        Ok(spent.next())
    }
}

impl Finished {
    /// When the server ends that stays up. Nothing once it is gone.
    pub fn runs_until(&self) -> Option<Timestamp> {
        let server = self.server.server().filter(|_| self.server.is_open());
        server.and_then(|server| server.proved_end)
    }
}
