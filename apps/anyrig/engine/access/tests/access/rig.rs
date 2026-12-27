//! One server with its record: at the fake provider, as a start leaves it, with ssh or without, or a person's own
//! one, as adding it does. Which of the three it is says the module `server` of the program of tests that this
//! belongs to.

use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyrig_access::{Ends, Host, LIMITS, Limits, Ran, Wanted};
use anyrig_base::{home::Home, stop::Asked};
use anyrig_fake::Fake;
use anyrig_store::Store;
use anyrig_types::{
    cause::Refusal,
    id::NodeId,
    record::{Body, Record, Run},
};

use crate::server::{Behind, More};

/// Long, so that a computer with far too much to do still answers within them. A test in which something never comes
/// shortens the one limit that it waits for, and no other one.
///
/// Only `stop` is short: a command that does not listen is told in the next way after it, and that changes nothing for a
/// test. One whose command has something to say at its end gives it more.
pub(crate) const PATIENT: Limits = Limits {
    connect: Duration::from_secs(30),
    answer: Duration::from_secs(20),
    stop: Duration::from_millis(400),
    lost: Duration::from_secs(30),
    question: Duration::from_secs(30),
    ..LIMITS
};

/// For the one limit that a test waits for.
pub(crate) const SOON: Duration = Duration::from_secs(1);

/// After this long a test takes it that something never comes. Nothing that works takes nearly as long.
pub(crate) const NEVER: Duration = Duration::from_secs(60);

pub(crate) struct Rig {
    /// Ends before the folder goes.
    pub(crate) doors: Behind,
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) fake: Fake,
    pub(crate) node: NodeId,
    pub(crate) record: Record,
    pub(crate) limits: Limits,
    /// What only this kind of server has.
    pub(crate) more: More,
    _dir: tempfile::TempDir,
}

/// A server with its record, and where it answers.
pub(crate) type ItsOwn = (Record, Behind, More);

/// Everything that was written into it so far.
#[derive(Clone, Default)]
pub(crate) struct Heard(Arc<Mutex<Vec<u8>>>);

impl Rig {
    pub(crate) async fn new() -> Self {
        Self::with(None).await
    }

    /// Everything around the server, which `more` and `doors` tell of.
    pub(crate) fn of(dir: tempfile::TempDir, home: Home, fake: Fake, server: ItsOwn) -> Self {
        let store = Store::open(&home).expect("a database");
        let (record, doors, more) = server;
        store.write(|write| write.put(&record)).expect("written");
        Self {
            node: record.owner.clone(),
            doors,
            home,
            store,
            fake,
            record,
            limits: PATIENT,
            more,
            _dir: dir,
        }
    }

    /// The record of a command whose end nobody here has seen. A rented server ends, and the command with it. On an
    /// own one it may go on, so that record stays open.
    pub(crate) fn assert_nobody_saw_its_end(run: &Run) {
        assert_eq!(run.exit_code, None);
        assert_eq!(
            (run.ended_at.is_none(), run.lost_at.is_some()),
            (crate::IS_OWN, crate::IS_OWN)
        );
    }

    pub(crate) fn host(&self) -> Host<'_> {
        Host {
            home: &self.home,
            store: &self.store,
            node: &self.node,
            clock: &self.fake,
            record: &self.record,
            limits: self.limits,
            route: self.route(),
        }
    }

    pub(crate) async fn try_run(&self, words: &[&str]) -> Result<Ran, Refusal> {
        self.run_with(words, None, Ends::default(), &Asked::default())
            .await
    }

    pub(crate) async fn run_with(
        &self,
        words: &[&str],
        folder: Option<&str>,
        ends: Ends,
        asked: &Asked,
    ) -> Result<Ran, Refusal> {
        let command: Vec<OsString> = words.iter().map(OsString::from).collect();
        let wanted = Wanted {
            command: &command,
            folder: folder.map(str::as_ref),
            samples: false,
            limit: None,
            container: None,
        };
        self.host().run(&wanted, ends, asked).await
    }

    /// The same, with samples of the server.
    #[cfg(target_os = "linux")]
    pub(crate) async fn run_sampled(&self, words: &[&str], asked: &Asked) -> Result<Ran, Refusal> {
        let command: Vec<OsString> = words.iter().map(OsString::from).collect();
        let wanted = Wanted {
            command: &command,
            folder: None,
            samples: true,
            container: None,
            limit: None,
        };
        self.host().run(&wanted, Ends::default(), asked).await
    }

    /// Runs it, and gives its code with what it printed.
    pub(crate) async fn run(&self, words: &[&str]) -> (u8, String, String) {
        let ran = self.try_run(words).await.expect("it ran");
        assert!(ran.is_whole);
        (ran.exit_code, read(&ran.stdout), read(&ran.stderr))
    }

    /// The records of what ran, oldest first.
    pub(crate) fn runs(&self) -> Vec<(Record, Run)> {
        let all = self.store.list(false).expect("read").sound;
        let run = |record: Record| match record.body.clone() {
            Body::Run(run) => Some((record, run)),
            _ => None,
        };
        all.into_iter().filter_map(run).collect()
    }
}

/// Puts a program with this text in this place, in one step. Another program writes the file: while this one, with all
/// its tests, had it open, a test beside this one could start something that holds it open too, and then nobody could
/// run it.
pub(crate) fn put_program(path: &Path, text: &str) {
    let mut sh = Command::new("sh");
    let script = "cat >\"$1.new\" && chmod 755 \"$1.new\" && mv -f \"$1.new\" \"$1\"";
    sh.args(["-c", script, "sh"])
        .arg(path)
        .stdin(Stdio::piped());
    let mut sh = sh.spawn().expect("sh starts");
    let mut input = sh.stdin.take().expect("a pipe");
    input.write_all(text.as_bytes()).expect("written");
    drop(input);
    assert!(sh.wait().expect("sh ends").success());
}

/// The clock of a server, as the scripts there read it. It goes with that of this computer, and a test can put it
/// forward, so that a limit comes when the test wants it and not after some seconds.
#[cfg(target_os = "linux")]
pub(crate) struct ServerClock(std::path::PathBuf);

#[cfg(target_os = "linux")]
impl ServerClock {
    /// The programs in this folder come first on the server. It has to be there before a command begins, because a shell
    /// looks for a program only once.
    pub(crate) fn new(programs: &Path) -> Self {
        let clock = Self(programs.with_file_name("clock-ahead"));
        clock.put_forward(Duration::ZERO);
        let ahead = clock.0.display();
        let text = format!(
            "#!/bin/sh\nnow=$(/usr/bin/date \"$@\") || exit\n\
             [ \"$*\" != +%s ] || now=$((now + $(cat '{ahead}')))\necho \"$now\"\n"
        );
        put_program(&programs.join("date"), &text);
        clock
    }

    pub(crate) fn put_forward(&self, by: Duration) {
        let new = self.0.with_extension("new");
        fs::write(&new, by.as_secs().to_string()).expect("written");
        fs::rename(&new, &self.0).expect("in one step");
    }
}

pub(crate) fn read(path: &Path) -> String {
    String::from_utf8(fs::read(path).expect("it is kept")).expect("text")
}

impl Heard {
    pub(crate) fn end(&self) -> Option<Box<dyn Write + Send>> {
        Some(Box::new(self.clone()))
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.0.lock().expect("no panic").clone()
    }

    /// Returns once this was written.
    pub(crate) async fn hears(&self, text: &str) {
        let has = |all: &[u8]| all.windows(text.len()).any(|part| part == text.as_bytes());
        let looks = async {
            while !has(&self.bytes()) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        tokio::time::timeout(NEVER, looks)
            .await
            .unwrap_or_else(|_| panic!("{text:?} never came"));
    }
}

impl Write for Heard {
    fn write(&mut self, piece: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("no panic").extend_from_slice(piece);
        Ok(piece.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
