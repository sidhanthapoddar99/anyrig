//! Machines that no ssh reaches. Each one is a folder on this computer, and the link to it starts Python there. So
//! everything that anyrig sends runs for real.

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use anyrig_provider_contract::{
    Failure, FailureKind, Inside,
    link::{INBOX, Link, Outcome, Part},
};
use async_trait::async_trait;
use rustix::process::{Pid, Signal, kill_process};
use tokio::process::Command;

use crate::{Fake, Operation, Trouble, trouble::lost_answer};

/// A machine ends when this file is there. A program on it writes that one.
const OFF: &str = "off";
/// What was on it no longer runs.
const DEAD: &str = "dead";
/// While this file is there, no call to any machine gets a word back, and none begins.
const SILENT: &str = "silent";
/// While this one is there, every call breaks.
const CUT: &str = "cut";
/// While this one is there, no program begins on a machine, and those that run go on.
const HELD: &str = "held";
/// How often a call looks for these.
const LOOK: Duration = Duration::from_millis(5);
/// The time in the cloud, for the programs on every machine.
const NOW: &str = "now";
/// The folder with the programs that a test puts before the system's own.
const PROGRAMS: &str = "programs";
/// The variable that every program on a machine has, with the machine's folder.
const MACHINE: &str = "FAKE_MACHINE";

pub(crate) const INSIDE: Inside = Inside {
    test: "test -d \"$FAKE_MACHINE\"",
    end: ": >\"$FAKE_MACHINE/off\"",
};

/// One machine, by its folder.
pub(crate) struct Machine(PathBuf);

impl Machine {
    /// The one with this ID, among all in this folder.
    pub(crate) fn of(all: &Path, id: &str) -> Self {
        Self(all.join(id))
    }

    pub(crate) fn make(&self) {
        for name in ["home", "content", "python", PROGRAMS] {
            fs::create_dir_all(self.0.join(name)).expect("a folder of the machine");
        }
        let text = include_str!("sitecustomize.py");
        fs::write(self.0.join("python/sitecustomize.py"), text).expect("written");
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    pub(crate) fn programs(&self) -> PathBuf {
        self.0.join(PROGRAMS)
    }

    pub(crate) fn is_there(&self) -> bool {
        self.0.join("content").is_dir() && !self.0.join(DEAD).exists()
    }

    /// Whether something on it has ended it.
    pub(crate) fn is_off(&self) -> bool {
        self.0.join(OFF).exists()
    }

    /// Its clock is wrong by this many seconds from now on.
    pub(crate) fn set_clock_off(&self, seconds: i64) {
        fs::write(self.0.join("clock-off"), seconds.to_string()).expect("written");
    }

    pub(crate) fn pass(&self, by: Duration) {
        replace(&self.0.join("passed"), &by.as_secs().to_string());
    }

    /// Every program on it stops, as when a provider takes a machine away.
    pub(crate) fn shut(&self) {
        if !self.is_there() {
            return;
        }
        fs::write(self.0.join(DEAD), "").expect("written");
        // One that was just starting another is gone in the first round, and the other one in the next.
        while self.stop(|_| true) > 0 {
            std::thread::sleep(LOOK);
        }
    }

    /// Stops the programs there whose words fit. Only one that carries this machine's own folder is ever meant.
    /// It says how many there were.
    pub(crate) fn stop(&self, fits: impl Fn(&[u8]) -> bool) -> usize {
        let mut count = 0;
        let mark = format!("{MACHINE}={}", self.0.display()).into_bytes();
        for one in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let id = one.file_name().to_string_lossy().parse().ok();
            let Some(pid) = id.and_then(Pid::from_raw) else {
                continue;
            };
            let read = |name: &str| fs::read(one.path().join(name)).unwrap_or_default();
            let is_on_it = read("environ")
                .split(|byte| *byte == 0)
                .any(|word| word == mark);
            if is_on_it && fits(&read("cmdline")) {
                let _ = kill_process(pid, Signal::KILL);
                count += 1;
            }
        }
        count
    }
}

/// The program that ends a machine from inside, by the word that it calls itself.
pub(crate) fn is_the_timer(words: &[u8]) -> bool {
    words.split(|byte| *byte == 0).nth(3) == Some(b"anyrig-end")
}

/// Tells every machine in this folder what time it is.
pub(crate) fn tell_time(all: &Path, second: i64) {
    if all.is_dir() {
        replace(&all.join(NOW), &second.to_string());
    }
}

/// Writes it as a whole, because the programs on a machine read it at any moment.
fn replace(file: &Path, text: &str) {
    let new = file.with_extension("new");
    fs::write(&new, text).expect("written");
    fs::rename(new, file).expect("renamed");
}

/// The way to one machine.
pub(crate) struct FakeLink {
    pub(crate) fake: Fake,
    pub(crate) id: String,
    /// The programs that this link runs now.
    pub(crate) running: Mutex<Vec<Pid>>,
}

impl FakeLink {
    fn machine(&self) -> Result<Machine, Failure> {
        let machine = self.fake.machine(&self.id);
        if machine.is_there() {
            return Ok(machine);
        }
        let why = "fake: the machine is gone";
        Err(Failure::new(FailureKind::Unreachable, why))
    }

    /// The trouble that waits for the next call over a link. One that stops the call comes back as its error.
    async fn trouble(&self) -> Result<Option<Trouble>, Failure> {
        let machines = self.fake.machines();
        if machines.join(CUT).exists() {
            return Err(no_way());
        }
        while machines.join(SILENT).exists() {
            tokio::time::sleep(LOOK).await;
        }
        self.fake.with(|cloud| cloud.trouble(Operation::Link))
    }

    /// Ends when the connections break, and a call that runs then breaks with them.
    async fn breaks(&self) {
        while !self.fake.machines().join(CUT).exists() {
            tokio::time::sleep(LOOK).await;
        }
    }

    /// The file behind a path. Everything that anyrig sends belongs in the folder for it. Any other one is refused,
    /// as a real server refuses a name that begins with a dot.
    fn file(&self, path: &str) -> Result<PathBuf, Failure> {
        let machine = self.machine()?;
        let own = machine.0.join("content").join(INBOX);
        let path = PathBuf::from(path);
        let is_plain = path
            .components()
            .all(|part| part != std::path::Component::ParentDir);
        if is_plain && path.starts_with(&own) {
            return Ok(path);
        }
        let why = format!(
            "fake: {} is outside the folder for what anyrig sends",
            path.display()
        );
        Err(Failure::new(FailureKind::NotAllowed, why))
    }

    fn list(&self) -> std::sync::MutexGuard<'_, Vec<Pid>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn run(&self, code: &str, out: &mut (dyn FnMut(&[u8]) + Send)) -> io::Result<Outcome> {
        let folder = self.fake.machine(&self.id).0;
        // As a file, because Python would read it from its input together with what the code reads there.
        let (reader, mut writer) = io::pipe()?;
        let (mut said, to_out) = io::pipe()?;
        let (mut errors, to_err) = io::pipe()?;
        let own = folder.join(PROGRAMS);
        let path = format!("{}:/usr/local/bin:/usr/bin:/bin", own.display());
        let mut child = Command::new("python3")
            .arg("-")
            .current_dir(folder.join("content"))
            .env_clear()
            .env("PATH", path)
            .env("HOME", folder.join("home"))
            .env("PYTHONPATH", folder.join("python"))
            .env(MACHINE, &folder)
            .stdin(Stdio::from(reader))
            .stdout(Stdio::from(to_out))
            .stderr(Stdio::from(to_err))
            .spawn()?;
        let pid = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw);
        self.list().extend(pid);
        let code = code.as_bytes().to_vec();
        let writing = tokio::task::spawn_blocking(move || writer.write_all(&code));
        let reading = tokio::task::spawn_blocking(move || {
            let mut text = String::new();
            errors.read_to_string(&mut text).map(|_| text)
        });
        let (send, mut take) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
        let copying = tokio::task::spawn_blocking(move || {
            let mut piece = vec![0; 64 * 1024];
            while let Ok(size @ 1..) = said.read(&mut piece) {
                if send.blocking_send(piece[..size].to_vec()).is_err() {
                    break;
                }
            }
        });
        while let Some(piece) = take.recv().await {
            out(&piece);
        }
        let _ = copying.await;
        let status = child.wait().await?;
        self.list().retain(|one| Some(*one) != pid);
        // A program that ended before it had read all of its text says so by its own end.
        let _ = writing.await;
        let errors = reading.await.ok().and_then(Result::ok).unwrap_or_default();
        Ok(match status.code() {
            Some(0) => Outcome::Done,
            Some(_) => {
                let last = errors.trim_end().lines().next_back().unwrap_or_default();
                let (name, text) = last.split_once(": ").unwrap_or((last, ""));
                Outcome::Raised {
                    name: name.to_owned(),
                    text: text.to_owned(),
                }
            }
            None => Outcome::Died,
        })
    }
}

#[async_trait]
impl Link for FakeLink {
    async fn code(
        &self,
        code: &str,
        out: &mut (dyn for<'a> FnMut(&'a [u8]) + Send),
    ) -> Result<Outcome, Failure> {
        let trouble = self.trouble().await?;
        if trouble == Some(Trouble::NeverAnswers) {
            std::future::pending::<()>().await;
        }
        while self.fake.machines().join(HELD).exists() {
            tokio::time::sleep(LOOK).await;
        }
        self.machine()?;
        let is_lost = trouble.is_some_and(Trouble::loses_answer);
        let silent = self.fake.machines().join(SILENT);
        let mut hand_over = |piece: &[u8]| {
            if !is_lost && !silent.exists() {
                out(piece);
            }
        };
        let outcome = tokio::select! {
            outcome = self.run(code, &mut hand_over) => outcome,
            () = self.breaks() => return Err(lost_answer()),
        };
        while silent.exists() {
            tokio::time::sleep(LOOK).await;
        }
        let outcome = outcome.map_err(|e| broken(&e))?;
        if is_lost {
            Err(lost_answer())
        } else {
            Ok(outcome)
        }
    }

    async fn interrupt(&self) -> Result<(), Failure> {
        for pid in self.list().iter() {
            let _ = kill_process(*pid, Signal::INT);
        }
        Ok(())
    }

    async fn put(&self, path: &str, part: Part, bytes: &[u8]) -> Result<(), Failure> {
        let trouble = self.trouble().await?;
        let file = self.file(path)?;
        let mut options = fs::OpenOptions::new();
        match part {
            Part::Whole | Part::First => options.create(true).write(true).truncate(true),
            Part::Next(_) | Part::Last => options.append(true),
        };
        let written = options
            .open(file)
            .and_then(|mut file| file.write_all(bytes));
        written.map_err(|e| broken(&e))?;
        if trouble.is_some_and(Trouble::loses_answer) {
            return Err(lost_answer());
        }
        Ok(())
    }

    async fn size(&self, path: &str) -> Result<Option<u64>, Failure> {
        self.trouble().await?;
        match fs::metadata(self.file(path)?) {
            Ok(its) => Ok(Some(its.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(broken(&e)),
        }
    }

    async fn read(&self, path: &str, range: Range<u64>) -> Result<Vec<u8>, Failure> {
        self.trouble().await?;
        self.fake.with(|cloud| cloud.trouble(Operation::LinkRead))?;
        let mut bytes = Vec::new();
        let mut file = fs::File::open(self.file(path)?).map_err(|e| broken(&e))?;
        file.seek(SeekFrom::Start(range.start))
            .and_then(|_| {
                let most = range.end.saturating_sub(range.start);
                file.take(most).read_to_end(&mut bytes)
            })
            .map_err(|e| broken(&e))?;
        Ok(bytes)
    }

    async fn remove(&self, path: &str) -> Result<(), Failure> {
        self.trouble().await?;
        match fs::remove_file(self.file(path)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(broken(&e)),
            _ => Ok(()),
        }
    }
}

fn no_way() -> Failure {
    Failure::new(
        FailureKind::Unreachable,
        "fake: the machine cannot be reached",
    )
}

/// Makes or removes the files that every call looks for.
pub(crate) fn set(all: &Path, is_silent: bool, is_cut: bool) {
    set_one(&all.join(SILENT), is_silent);
    set_one(&all.join(CUT), is_cut);
}

pub(crate) fn hold(all: &Path, is_held: bool) {
    set_one(&all.join(HELD), is_held);
}

fn set_one(file: &Path, is_on: bool) {
    if is_on {
        fs::write(file, "").expect("written");
    } else if file.exists() {
        fs::remove_file(file).expect("removed");
    }
}

fn broken(error: &io::Error) -> Failure {
    Failure::new(FailureKind::NoAnswer, format!("fake: {error}"))
}
