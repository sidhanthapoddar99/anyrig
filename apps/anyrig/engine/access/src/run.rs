//! A command on a server: what it prints, what it ends with, and a record of it here.

mod why;

use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    future::pending,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use anyrig_base::{files, home::Home, lock::Lock, random, steps, stop::Asked};
use anyrig_store::Store;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::{OWN, Process},
    record::{Body, EndedBy, RECORD_VERSION, Record, Run},
    words::clean,
};
use jiff::{SignedDuration, Timestamp};

use crate::{
    Access, Host,
    copy::{Stands, from_the_last, place},
    left::Remains,
    script::{self, Around, What},
    session::{Closed, Event, Failed, Session, Sink},
};

/// A run is called by the beginning of its command.
const NAME: usize = 60;

/// What is said of a command before the server has answered.
const NOT_SAID: &str = "the server had not said yet that it is gone";
/// How much longer than its two waits the server may take to end a command, because it looks at every process.
const ENDING: Duration = Duration::from_secs(5);

/// What to run.
pub struct Wanted<'w> {
    /// The program and its arguments. They arrive byte for byte.
    pub command: &'w [OsString],
    /// The folder on the server. Without one it is the folder of the last push, and the user's home there only
    /// when nothing was ever pushed. On an own server it is the work folder then. One without `/` or `~` in front
    /// begins in that same folder.
    pub folder: Option<&'w OsStr>,
    /// The server ends the command after this time, by its own clock, also when this computer is gone.
    pub limit: Option<Duration>,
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
}

/// How a command went, as far as it can be told from here.
#[derive(Debug, Default)]
struct Seen {
    code: Option<u8>,
    /// Its limit has ended it.
    is_late: bool,
    is_whole: bool,
    /// What came of ending it, by somebody here or by its limit. Nothing when it ended by itself.
    stopped: Option<Stopped>,
    /// What `ssh` said.
    said: String,
}

/// The shortest and the longest limit of a command. A longer one is a job for days, which nobody watches.
const LIMIT: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_hours(30 * 24);

#[derive(Debug, PartialEq, Eq)]
enum Stopped {
    /// The server says that nothing of it is left.
    AllGone,
    /// These are left, or nobody knows.
    Left(String),
}

impl Seen {
    /// Whether nothing of it is left. What the server said about the rest counts, and not only that the command
    /// itself has ended.
    fn is_gone(&self) -> bool {
        match &self.stopped {
            Some(stopped) => *stopped == Stopped::AllGone,
            None => self.code.is_some(),
        }
    }

    /// Nothing when it ended by itself.
    const fn ended_by(&self) -> Option<EndedBy> {
        match (self.is_late, &self.stopped) {
            (true, _) => Some(EndedBy::Limit),
            (false, Some(_)) => Some(EndedBy::Stop),
            (false, None) => None,
        }
    }
}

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
        self.end()?;
        if wanted.limit.is_some_and(|limit| !LIMIT.contains(&limit)) {
            return Err(Refusal::new(
                Cause::Usage,
                "The limit of a command is from one second to 30 days",
                "Give another one, such as --limit 30m",
            ));
        }
        self.settle_runs()?;
        let mut record = self.plan(wanted)?;
        let access = self.access();
        let begun = self.begin_run(&access, wanted, &record.id);
        let (mut session, runs_in) = tokio::select! {
            begun = begun => begun?,
            // Its script goes when the connection to it does, because the word to begin never comes.
            () = asked.reaches(1) => return Err(Refusal::new(
                Cause::Stopped,
                "It was told to stop, and nothing ran",
                "Ask again when you need it",
            )),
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
        let seen = self.follow(&access, session, &record.id, asked).await;
        steps::reached("run.ended");
        let ended_at = self.clock.now();
        if self.is_own() && !seen.is_gone() {
            // Nothing ends an own server, so the command there may go on for ever. Its record stays open until
            // the server says that nothing of it is left.
            self.lose_run(&mut record, ended_at)?;
        } else {
            self.close_run(&mut record, ended_at, seen.code, seen.ended_by())?;
        }
        let id = &record.id;
        match (&seen.stopped, seen.code) {
            (Some(stopped), _) if seen.is_late => {
                let limit = wanted.limit.unwrap_or_default();
                Err(self.late(limit, stopped, id, &folder))
            }
            (Some(stopped), _) => Err(self.stopped(stopped, id, &folder)),
            (None, None) => Err(self.lost(&seen.said, ended_at, id, &folder)),
            (None, Some(exit_code)) => Ok(Ran {
                record,
                exit_code,
                ended_at,
                stdout,
                stderr,
                is_whole: seen.is_whole,
            }),
        }
    }

    /// Follows a command until it has ended, and one that reached its limit until the server has ended the rest.
    async fn follow(
        &self,
        access: &Access,
        session: Session,
        run: &RecordId,
        asked: &Asked,
    ) -> Seen {
        let (process, born) = (session.process, session.born.clone());
        let mut seen = watch(access, session, run, asked).await;
        if seen.is_late && seen.stopped.is_none() {
            // The server says that the limit came as soon as the command itself has ended. It may still be ending
            // what that one started, so nobody knows yet whether something is left.
            let what = What::Wait(self.limits.stop * 2 + ENDING);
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
    async fn begin_run(
        &self,
        access: &Access,
        wanted: &Wanted<'_>,
        id: &RecordId,
    ) -> Result<(Session, Option<OsString>), Refusal> {
        let mut has_waited_in_vain = false;
        loop {
            let last = self.last_folder()?;
            let mut makes = None;
            let (folder, busy) = match wanted.folder {
                Some(folder) => (Some(from_the_last(folder, last.as_deref())), last),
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
            let around = Around {
                folder: folder.as_deref(),
                makes: makes.as_deref(),
                busy: places,
                limit: wanted.limit,
                wait: self.limits.stop,
            };
            let script = script::run(&secret, id, wanted.command, around)?;
            match access.begin(&secret, &script).await {
                Ok(session) => return Ok((session, folder)),
                Err(Failed::Moving) => {}
                Err(failed) => return Err(access.refusal(failed)),
            }
            for one in places {
                let settled = access
                    .settle_moving(busy.as_deref().unwrap_or_default(), one, None)
                    .await;
                match settled {
                    Err(_) if wanted.folder.is_some() => has_waited_in_vain = true,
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
                price_per_hour: match &self.own {
                    Some(Ok(own)) => Some(own.price_per_hour),
                    _ => None,
                },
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
        if let Body::Run(run) = &mut record.body {
            run.lost_at = run.lost_at.or(Some(at));
        }
        record.changed_at = at;
        self.store.write(|write| write.put(record))?;
        files::remove(&self.home.lock(record.id.as_str()))
    }

    /// Closes the runs whose anyrig died. Nobody has seen how they ended, and their records say so. One on an own
    /// server stays open and counts as lost from sight, because nothing has ended that server since. This asks
    /// no server.
    pub fn settle_runs(&self) -> Result<(), Refusal> {
        for record in self.store.list(true)?.sound {
            if !matches!(record.body, Body::Run(_)) || record.owner != *self.node {
                continue;
            }
            let Some(_lock) = Lock::try_take(&self.home.lock(record.id.as_str()))? else {
                continue;
            };
            // Read again under the lock, because its anyrig may just have finished.
            let row = self.store.get(&record.id)?;
            if let Some(anyrig_store::Row::Sound(mut record)) = row.filter(|row| row.is_open()) {
                if record.account.provider == OWN {
                    self.lose_run(&mut record, self.clock.now())?;
                } else {
                    self.close_run(&mut record, self.clock.now(), None, None)?;
                }
            } else {
                files::remove(&self.home.lock(record.id.as_str()))?;
            }
        }
        Ok(())
    }
}

/// Follows a command until it has ended and everything that it printed is here.
async fn watch(access: &Access, mut session: Session, run: &RecordId, asked: &Asked) -> Seen {
    let mut seen = Seen {
        is_whole: true,
        ..Seen::default()
    };
    let (process, born) = (session.process, session.born.clone());
    let mut has_no_reader = false;
    let mut stopping: Option<Pin<Box<dyn Future<Output = Stopped> + '_>>> = None;
    let (mut ssh, mut open_streams) = (None, 2);
    let mut asks = 0;
    let mut most: Option<tokio::time::Instant> = None;
    while ssh.is_none() || open_streams > 0 || stopping.is_some() {
        let stop = async {
            match &mut stopping {
                Some(stop) => stop.await,
                None => pending().await,
            }
        };
        let too_long = async {
            match most {
                Some(most) => tokio::time::sleep_until(most).await,
                None => pending().await,
            }
        };
        tokio::select! {
            Some(event) = session.events.recv(), if open_streams > 0 => match event {
                Event::Code(code) => seen.code = Some(code),
                Event::Late => seen.is_late = true,
                Event::Closed(closed) => {
                    open_streams -= 1;
                    seen.is_whole &= closed == Closed::Whole;
                    has_no_reader |= closed == Closed::NoReader;
                }
                _ => {}
            },
            status = session.child.wait(), if ssh.is_none() => ssh = Some(status.ok()),
            () = asked.reaches(asks + 1) => {
                asks += 1;
                if asks == 1 {
                    let what = What::End(access.limits.stop);
                    stopping = Some(Box::pin(access.stop(process, born.as_deref(), run, what)));
                    seen.stopped = Some(Stopped::Left(NOT_SAID.to_owned()));
                } else {
                    break;
                }
            }
            stopped = stop => {
                stopping = None;
                let is_gone = stopped == Stopped::AllGone;
                seen.stopped = Some(stopped);
                if !is_gone {
                    break;
                }
                // Its last words are on their way.
                most = Some(tokio::time::Instant::now() + access.limits.answer);
            }
            () = too_long => break,
        }
    }
    if has_no_reader && seen.code.is_none() {
        // The mark with the code had nobody to go to either. `ssh` still ends with the same code, and with
        // 255 when the connection broke.
        let code = ssh.flatten().and_then(|status| status.code());
        let code = code.and_then(|code| u8::try_from(code).ok());
        seen.code = code.filter(|code| *code != 255);
    }
    seen.said = session.said();
    seen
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

impl Access {
    /// Ends a command that this program follows, or waits for its limit to do it. The connection to it stands, so
    /// its number is still its own.
    async fn stop(&self, process: u32, born: Option<&str>, run: &RecordId, what: What) -> Stopped {
        match self.left_of(process, born, run, what).await {
            Remains::Nothing | Remains::Restarted => Stopped::AllGone,
            Remains::These(left) => {
                Stopped::Left(format!("these of its processes are left: {left}"))
            }
            Remains::NotKnown(why) => Stopped::Left(why),
        }
    }
}

fn new_file(path: &Path) -> Result<File, Refusal> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(files::FILE_MODE)
        .open(path)
        .map_err(|e| files::refusal(path, "made", &e))
}
