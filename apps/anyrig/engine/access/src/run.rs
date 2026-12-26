//! A command on a server: what it prints, what it ends with, and a record of it here.

mod watch;
mod why;

use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

use anyrig_base::{files, home::Home, lock::Lock, random, secrets, steps, stop::Asked};
use anyrig_store::{Row, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    own::{OWN, Process},
    record::{Body, EndedBy, RECORD_VERSION, Record, Run},
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    Access, Container, Host,
    copy::{Stands, from_the_last, place},
    run::watch::{NOT_SAID, Seen, Stopped, watch},
    samples::{Samples, Sampling},
    script::{self, Around, KILLING, What},
    session::{Failed, Session, Sink},
};

/// A run is called by the beginning of its command.
const NAME: usize = 60;

/// What to run.
#[derive(Clone, Copy)]
pub struct Wanted<'w> {
    /// The program and its arguments. They arrive byte for byte.
    pub command: &'w [OsString],
    /// The folder on the server. Without one it is the folder of the last push, and the user's home there only
    /// when nothing was ever pushed. On an own server it is the work folder then. One without `/` or `~` in front
    /// begins in that same folder.
    pub folder: Option<&'w OsStr>,
    /// Whether to keep what the server does meanwhile, once a second.
    pub samples: bool,
    /// The server ends the command after this time, by its own clock, also when this computer is gone.
    pub limit: Option<Duration>,
    /// The container that it runs in. `Host::run_in` puts it here.
    pub container: Option<&'w Container>,
}

/// The caller's own ends of the three streams. What the command prints is kept here with and without them.
#[derive(Default)]
pub struct Ends {
    pub input: Option<Box<dyn Read + Send>>,
    pub out: Option<Box<dyn Write + Send>>,
    pub err: Option<Box<dyn Write + Send>>,
}

/// A command that ended by itself.
#[derive(Clone, Debug)]
pub struct Ran {
    pub record: Record,
    /// Its own code. One that a signal ended has 128 and the signal's number, as in a shell.
    pub exit_code: u8,
    pub ended_at: Timestamp,
    pub stdout: PathBuf,
    pub stderr: PathBuf,
    /// Whether the two files hold all that it printed.
    pub is_whole: bool,
    /// Nothing when no samples were asked for.
    pub samples: Option<Sampling>,
}

/// A command that gave no code, or that never ran.
#[derive(Clone, Debug)]
pub struct NotRun {
    pub why: Refusal,
    /// What of that is true also once the server is gone.
    pub happened: String,
    /// The folder with what it had printed. Nothing when it certainly never ran.
    pub printed: Option<PathBuf>,
}

impl From<Refusal> for NotRun {
    fn from(why: Refusal) -> Self {
        Self {
            happened: why.message.clone(),
            why,
            printed: None,
        }
    }
}

/// Makes the script for a command from the secret of its marks, and from the folder that it runs in with the places
/// where a push would be moving files.
pub(crate) type Make<'m> = &'m dyn Fn(&str, Around<'_>) -> Result<String, Refusal>;

/// The shortest and the longest limit of a command. A longer one is a job for days, which nobody watches.
const LIMIT: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_hours(30 * 24);

impl Host<'_> {
    /// Runs a command to its end. The first time it is asked to stop, it ends the command on the server with
    /// everything that this one started. The second time it gives up at once.
    ///
    /// A command that ended gives its code, whatever that is. Everything else is a refusal: a broken
    /// connection is never taken for an end of the command.
    pub async fn run(
        &self,
        wanted: &Wanted<'_>,
        ends: Ends,
        asked: &Asked,
    ) -> Result<Ran, Refusal> {
        let ran = self.run_or_say(wanted, ends, asked).await;
        ran.map_err(|not| not.why)
    }

    /// The same, for a caller that has to know whether the command ran at all.
    pub async fn run_or_say(
        &self,
        wanted: &Wanted<'_>,
        ends: Ends,
        asked: &Asked,
    ) -> Result<Ran, NotRun> {
        self.end()?;
        if wanted.limit.is_some_and(|limit| !LIMIT.contains(&limit)) {
            return Err(NotRun::from(Refusal::new(
                Cause::Usage,
                "The limit of a command is from one second to 30 days",
                "Give another one, such as --limit 30m",
            )));
        }
        self.settle_runs()?;
        let mut record = self.plan(wanted)?;
        // The first contact with a machine can take its time as well.
        let begun = async {
            let access = self.access().await?;
            let inside = wanted
                .container
                .map(|container| container.words(wanted.command));
            let command = inside.as_deref().unwrap_or(wanted.command);
            let make = |secret: &str, place: Around<'_>| {
                let around = Around {
                    limit: wanted.limit,
                    wait: self.limits.stop,
                    samples: wanted.samples,
                    ..place
                };
                script::run(secret, &record.id, command, around)
            };
            let (session, folder) = self.begin_run(&access, wanted.folder, &make).await?;
            Ok::<_, Refusal>((access, session, folder))
        };
        let (access, mut session, runs_in) = tokio::select! {
            begun = begun => begun?,
            // Its script goes when the connection to it does, because the word to begin never comes.
            () = asked.reaches(1) => return Err(NotRun::from(Refusal::new(
                Cause::Stopped,
                "It was told to stop, and nothing ran",
                "Ask again when you need it",
            ))),
        };
        if let Body::Run(run) = &mut record.body {
            run.folder = runs_in.map(|folder| folder.to_string_lossy().into_owned());
            run.process = session.born.clone().map(|born| Process {
                number: session.process,
                born,
            });
            let limit = wanted
                .limit
                .and_then(|limit| SignedDuration::try_from(limit).ok());
            run.ends_at = limit.and_then(|limit| self.clock.now().checked_add(limit).ok());
        }
        let folder = self.home.run(&record.id);
        files::private_folder(&folder)?;
        let (stdout, stderr) = (self.home.stdout(&record.id), self.home.stderr(&record.id));
        let out = Sink {
            file: Some(new_file(&stdout)?),
            also: ends.out,
        };
        let err = Sink {
            file: Some(new_file(&stderr)?),
            also: ends.err,
        };
        let _watched = Lock::try_take(&self.home.lock(record.id.as_str()))?;
        self.store.write(|write| write.put(&record))?;
        steps::reached("run.recorded");
        session.go(ends.input, out, err);
        steps::reached("run.started");
        let id = record.id.clone();
        let samples = wanted
            .samples
            .then(|| Samples::new(self.store, self.clock, &mut record));
        let seen = self.follow(&access, session, &id, samples, asked).await;
        steps::reached("run.ended");
        let ended_at = self.clock.now();
        let written = if self.is_own() && !seen.is_gone() {
            // Nothing ends an own server, so the command there may go on for ever. Its record stays open until
            // the server says that nothing of it is left.
            self.lose_run(&mut record, ended_at)
        } else {
            self.close_run(&mut record, ended_at, seen.code, seen.ended_by())
        };
        let not = |(why, happened)| NotRun {
            why,
            happened,
            printed: Some(folder.clone()),
        };
        if let Err(why) = written {
            let happened = why.message.clone();
            return Err(not((why, happened)));
        }
        match (&seen.stopped, seen.code) {
            (Some(stopped), _) if seen.is_late => {
                let limit = wanted.limit.unwrap_or_default();
                Err(not(self.late(limit, stopped, &id, &folder)))
            }
            (Some(stopped), _) => Err(not(self.stopped(stopped, &id, &folder))),
            (None, None) => Err(not(self.lost(&seen.said, ended_at, &id, &folder))),
            (None, Some(exit_code)) => Ok(Ran {
                record,
                exit_code,
                ended_at,
                stdout,
                stderr,
                is_whole: seen.is_whole,
                samples: seen.samples,
            }),
        }
    }

    /// Follows a command until it has ended, and one that reached its limit until the server has ended the rest.
    async fn follow(
        &self,
        access: &Access,
        session: Session,
        run: &RecordId,
        samples: Option<Samples<'_>>,
        asked: &Asked,
    ) -> Seen {
        let (process, born) = (session.process, session.born.clone());
        let mut seen = watch(access, session, run, samples, asked).await;
        if seen.is_late && seen.stopped.is_none() {
            // The server says that the limit came as soon as the command itself has ended. It may still be ending
            // what that one started, so nobody knows yet whether something is left.
            let what = What::Wait(self.limits.stop * 2 + KILLING + self.limits.looks);
            seen.stopped = Some(tokio::select! {
                stopped = access.stop(process, born.as_deref(), run, what) => stopped,
                () = asked.reaches(1) => Stopped::Left(NOT_SAID.to_owned()),
            });
        }
        seen
    }

    /// Brings the command to the server, where it waits for the word to begin. It also gives the folder.
    ///
    /// A command waits while a push moves files, and only for that short step. With a folder named it runs
    /// also when that step cannot be finished, because somebody has to be able to look.
    pub(crate) async fn begin_run(
        &self,
        access: &Access,
        wanted: Option<&OsStr>,
        make: Make<'_>,
    ) -> Result<(Session, Option<OsString>), Refusal> {
        let mut has_waited_in_vain = false;
        loop {
            let last = self.last_folder()?;
            let mut makes = None;
            let (folder, busy) = match wanted {
                Some(folder) => {
                    let whole = from_the_last(folder, last.as_deref());
                    // One that begins in the work folder may be the first use of that.
                    let work = self
                        .work_folder()
                        .filter(|work| last.as_ref() == Some(work));
                    makes = work.filter(|_| whole != folder);
                    (Some(whole), last)
                }
                None => match self.stands().await? {
                    Stands::InTheHome => (None, None),
                    Stands::AtWork(folder) => {
                        makes = Some(folder.clone());
                        (Some(folder.into()), None)
                    }
                    Stands::In(folder) => (Some(folder.clone().into()), Some(folder)),
                },
            };
            let busy = busy.filter(|_| !has_waited_in_vain);
            let places = busy.as_deref().map(place::both_places);
            let places = places.as_ref().map_or(&[][..], |both| &both[..]);
            let secret = random::bytes::<16>()?.map(|byte| format!("{byte:02x}"));
            let secret = secret.concat();
            let place = Around {
                folder: folder.as_deref(),
                makes: makes.as_deref(),
                busy: places,
                ..Around::default()
            };
            let script = make(&secret, place)?;
            match access.begin(&secret, &script, true).await {
                Ok(session) => return Ok((session, folder)),
                Err(Failed::Moving) => {}
                Err(failed) => return Err(access.refusal(failed)),
            }
            for one in places {
                let settled = access
                    .settle_moving(busy.as_deref().unwrap_or_default(), one, None)
                    .await;
                match settled {
                    Err(_) if wanted.is_some() => has_waited_in_vain = true,
                    settled => settled?,
                }
            }
        }
    }

    fn plan(&self, wanted: &Wanted<'_>) -> Result<Record, Refusal> {
        let words = wanted.command.iter();
        let command: Vec<_> = words
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        // A name that begins with a dash is a misplaced option much more often than a program.
        if command
            .first()
            .is_none_or(|name| name.is_empty() || name.starts_with('-'))
        {
            return Err(Refusal::new(
                Cause::Usage,
                "No program was named to run on the server",
                "Give it behind two dashes, such as: anyrig exec demo -- uname -a",
            ));
        }
        let command = match wanted.container {
            Some(container) => container.text(command),
            None => command,
        };
        // Only what is written down. The server gets the words of `wanted`.
        let command = secrets::hide(&command);
        let now = self.clock.now();
        Ok(Record {
            version: RECORD_VERSION,
            id: random::record_id(now)?,
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: clean(&command.join(" ")).chars().take(NAME).collect(),
            description: String::new(),
            project: self.record.project.clone(),
            account: self.record.account.clone(),
            labels: self.record.labels.clone(),
            created_at: now,
            changed_at: now,
            body: Body::Run(Run {
                price_per_hour: self.entry().map(|entry| entry.price_per_hour),
                ..Run::new(self.record.id.clone(), command)
            }),
        })
    }

    pub(crate) fn close_run(
        &self,
        record: &mut Record,
        at: Timestamp,
        code: Option<u8>,
        why: Option<EndedBy>,
    ) -> Result<(), Refusal> {
        close(self.home, self.store, record, (at, code, why))
    }

    /// Writes down that nobody follows this run any more. It stays open, because it may still run.
    fn lose_run(&self, record: &mut Record, at: Timestamp) -> Result<(), Refusal> {
        lose(self.home, self.store, record, at)
    }

    /// Settles the runs here whose anyrig died, see [`settle_runs`].
    pub fn settle_runs(&self) -> Result<(), Refusal> {
        settle_runs(self.home, self.store, self.node, self.clock.now())
    }
}

/// Closes the runs whose anyrig died, whatever server they belong to. Nobody has seen how they ended, and their
/// records say so. One on an own server stays open and counts as lost from sight, because nothing has ended that
/// server since. This asks no server.
pub fn settle_runs(
    home: &Home,
    store: &Store,
    node: &NodeId,
    now: Timestamp,
) -> Result<(), Refusal> {
    for record in store.list(true)?.sound {
        if !matches!(record.body, Body::Run(_)) || record.owner != *node {
            continue;
        }
        let Some(_lock) = Lock::try_take(&home.lock(record.id.as_str()))? else {
            continue;
        };
        // Read again under the lock, because its anyrig may just have finished.
        let row = store.get(&record.id)?;
        if let Some(Row::Sound(mut record)) = row.filter(Row::is_open) {
            if record.account.provider == OWN {
                lose(home, store, &mut record, now)?;
            } else {
                close(home, store, &mut record, (now, None, None))?;
            }
        } else {
            files::remove(&home.lock(record.id.as_str()))?;
        }
    }
    Ok(())
}

fn lose(home: &Home, store: &Store, record: &mut Record, at: Timestamp) -> Result<(), Refusal> {
    if let Body::Run(run) = &mut record.body {
        run.lost_at = run.lost_at.or(Some(at));
    }
    record.changed_at = at;
    store.write(|write| write.put(record))?;
    files::remove(&home.lock(record.id.as_str()))
}

/// Writes down how a run ended, and why when it did not end by itself.
pub(crate) fn close(
    home: &Home,
    store: &Store,
    record: &mut Record,
    (at, code, why): (Timestamp, Option<u8>, Option<EndedBy>),
) -> Result<(), Refusal> {
    if let Body::Run(run) = &mut record.body {
        run.ended_at = Some(at);
        run.exit_code = code.map(i32::from);
        run.ended_by = why;
    }
    record.changed_at = at;
    store.write(|write| write.put(record))?;
    files::remove(&home.lock(record.id.as_str()))
}

fn new_file(path: &Path) -> Result<File, Refusal> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(files::FILE_MODE)
        .open(path)
        .map_err(|e| files::refusal(path, "made", &e))
}
