//! A command on a server: what it prints, what it ends with, and a record of it here.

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

use anyrig_base::{files, lock::Lock, random, steps, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, RECORD_VERSION, Record, Run},
    words::{clean, span},
};
use jiff::Timestamp;

use crate::{
    Access, Host, Way,
    copy::{Stands, from_the_last, place},
    samples::{Samples, Sampling},
    script::{self, ALL_GONE},
    session::{Closed, Event, Failed, Session, Sink},
    tools,
};

/// A run is called by the beginning of its command.
const NAME: usize = 60;

/// What to run.
pub struct Wanted<'w> {
    /// The program and its arguments. They arrive byte for byte.
    pub command: &'w [OsString],
    /// The folder on the server. Without one it is the folder of the last push, and the user's home there only
    /// when nothing was ever pushed. One without `/` or `~` in front begins in that same folder.
    pub folder: Option<&'w OsStr>,
    /// Whether to keep what the server does meanwhile, once a second.
    pub samples: bool,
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

/// How a command went, as far as it can be told from here.
#[derive(Debug, Default)]
struct Seen {
    code: Option<u8>,
    is_whole: bool,
    /// What came of ending it. Nothing when nobody asked for that.
    stopped: Option<Stopped>,
    /// What `ssh` said.
    said: String,
    samples: Option<Sampling>,
}

#[derive(Debug, PartialEq, Eq)]
enum Stopped {
    /// The server says that nothing of it is left.
    AllGone,
    /// These are left, or nobody knows.
    Left(String),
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
        self.settle_runs()?;
        let mut record = self.plan(wanted)?;
        // The first contact with a machine can take its time as well.
        let begun = async {
            let access = self.access().await?;
            let (session, folder) = self.begin_run(&access, wanted, &record.id).await?;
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
        let seen = watch(&access, session, &id, samples, asked).await;
        steps::reached("run.ended");
        let ended_at = self.clock.now();
        let not = |why: Refusal, happened| NotRun {
            happened,
            why,
            printed: Some(folder.clone()),
        };
        if let Err(why) = self.close_run(&mut record, ended_at, seen.code) {
            let happened = why.message.clone();
            return Err(not(why, happened));
        }
        match (&seen.stopped, seen.code) {
            (Some(stopped), _) => Err(not(
                self.stopped(stopped, &folder),
                "It was told to stop".to_owned(),
            )),
            (None, None) => {
                let (why, happened) = self.lost(&seen.said, ended_at, &folder);
                Err(not(why, happened))
            }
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
            let (folder, busy) = match wanted.folder {
                Some(folder) => (Some(from_the_last(folder, last.as_deref())), last),
                None => match self.stands().await? {
                    Stands::InTheHome => (None, None),
                    Stands::In(folder) => (Some(folder.clone().into()), Some(folder)),
                },
            };
            let busy = busy.filter(|_| !has_waited_in_vain);
            let places = busy.as_deref().map(place::both_places);
            let places = places.as_ref().map_or(&[][..], |both| &both[..]);
            let secret = random::bytes::<16>()?.map(|byte| format!("{byte:02x}"));
            let secret = secret.concat();
            let (command, samples) = (wanted.command, wanted.samples);
            let script = script::run(&secret, id, command, folder.as_deref(), places, samples)?;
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
                server: self.record.id.clone(),
                command,
                folder: None,
                ended_at: None,
                exit_code: None,
                sampled: None,
            }),
        })
    }

    fn close_run(
        &self,
        record: &mut Record,
        at: Timestamp,
        code: Option<u8>,
    ) -> Result<(), Refusal> {
        if let Body::Run(run) = &mut record.body {
            run.ended_at = Some(at);
            run.exit_code = code.map(i32::from);
        }
        record.changed_at = at;
        self.store.write(|write| write.put(record))?;
        files::remove(&self.home.lock(record.id.as_str()))
    }

    /// Closes the runs whose anyrig died. Nobody has seen how they ended, and their records say so.
    fn settle_runs(&self) -> Result<(), Refusal> {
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
                self.close_run(&mut record, self.clock.now(), None)?;
            } else {
                files::remove(&self.home.lock(record.id.as_str()))?;
            }
        }
        Ok(())
    }

    fn stopped(&self, stopped: &Stopped, folder: &Path) -> Refusal {
        let (name, id) = (clean(&self.record.name), &self.record.id);
        let kept = format!("What it had printed is in {}", folder.display());
        match stopped {
            Stopped::AllGone => Refusal::new(
                Cause::Stopped,
                format!(
                    "It was told to stop. The command on {name} was ended, with everything it had started"
                ),
                format!("Run it again when you need it. {kept}"),
            ),
            Stopped::Left(what) => Refusal::new(
                Cause::Stopped,
                format!("It was told to stop, and the command may still run on {name}: {what}"),
                format!("Look at it: anyrig exec {id} -- ps -ef. {kept}"),
            ),
        }
    }

    /// The refusal, and what of it is true also once the server is gone.
    fn lost(&self, said: &str, now: Timestamp, folder: &Path) -> (Refusal, String) {
        let (name, id) = (clean(&self.record.name), &self.record.id);
        let kept = format!("What it had printed is in {}", folder.display());
        let end = self.record.server().and_then(|server| server.proved_end);
        if let Some(end) = end.filter(|end| *end <= now) {
            let past = span(now.duration_since(end));
            let happened = format!(
                "The connection to {name} broke while the command ran. The server was to end by itself {past} \
                 ago, and the command with it"
            );
            let why = Refusal::new(
                Cause::ConnectionLost,
                happened.clone(),
                format!("Give the next one more time: anyrig extend. {kept}"),
            );
            return (why, happened);
        }
        let last = said.lines().rev().find(|line| !line.trim().is_empty());
        let why = last.map_or_else(String::new, |line| format!(" ({})", clean(line.trim())));
        let happened = format!("The connection to {name} broke while the command ran{why}");
        let why = Refusal::new(
            Cause::ConnectionLost,
            format!("{happened}. Nobody can tell how it ends, and it may still run there"),
            format!("Look at it: anyrig exec {id} -- ps -ef. {kept}"),
        );
        (why, happened)
    }
}

/// Follows a command until it has ended and everything that it printed is here.
async fn watch(
    access: &Access,
    mut session: Session,
    run: &RecordId,
    mut samples: Option<Samples<'_>>,
    asked: &Asked,
) -> Seen {
    let mut seen = Seen {
        is_whole: true,
        ..Seen::default()
    };
    let process = session.process;
    let mut has_no_reader = false;
    let mut stopping: Option<Pin<Box<dyn Future<Output = Stopped> + '_>>> = None;
    let (mut carried, mut open_streams) = (None, 2);
    let mut asks = 0;
    let mut most: Option<tokio::time::Instant> = None;
    while carried.is_none() || open_streams > 0 || stopping.is_some() {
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
                Event::Reading(word) => {
                    if let Some(samples) = &mut samples {
                        samples.take(&word);
                    }
                }
                Event::Closed(closed) => {
                    open_streams -= 1;
                    seen.is_whole &= closed == Closed::Whole;
                    has_no_reader |= closed == Closed::NoReader;
                }
                Event::At(_) | Event::NoFolder | Event::Moving => {}
            },
            code = session.carrier.ends(), if carried.is_none() => {
                seen.is_whole &= !session.carrier.has_lost(code);
                carried = Some(code);
            }
            () = asked.reaches(asks + 1) => {
                asks += 1;
                if asks == 1 {
                    stopping = Some(Box::pin(access.stop(process, run)));
                    seen.stopped = Some(Stopped::Left("the server had not said yet that it is gone".to_owned()));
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
        // The mark with the code had nobody to go to either. What carried the script still knows it.
        seen.code = carried.flatten();
    }
    seen.said = session.said();
    seen.samples = samples.map(Samples::end);
    seen
}

impl Access {
    async fn stop(&self, process: u32, run: &RecordId) -> Stopped {
        let script = script::stop(process, run, self.limits.stop);
        // The script counts in whole seconds, and takes a few more when it has to kill.
        let most = self.limits.connect + self.limits.stop * 2 + Duration::from_secs(5);
        let unknown = |why: &str| Stopped::Left(why.to_owned());
        match self.aside(&script, most).await {
            Some(said) => match said.trim() {
                ALL_GONE => Stopped::AllGone,
                "unknown" | "" => unknown("the server cannot say what is left of it"),
                left => Stopped::Left(format!("these of its processes are left: {left}")),
            },
            None => unknown("the server gave no answer"),
        }
    }

    /// Runs a short script beside what runs there already, and gives what it printed. Nothing when it did not come
    /// to its end in this time.
    async fn aside(&self, script: &str, most: Duration) -> Option<String> {
        if let Way::Link(over) = &self.way {
            return self.linked_aside(over, script, most).await.ok();
        }
        let mut command = self.ssh();
        Self::remote(&mut command, script);
        let done = tools::run(command, most).await.ok()?;
        done.is_good.then_some(done.out)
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
