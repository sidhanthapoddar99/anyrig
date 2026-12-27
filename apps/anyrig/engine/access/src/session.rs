//! One run of a script on the server, with its three streams.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::PathBuf,
    process::Stdio,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use tokio::{
    process::Child,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::timeout,
};

use crate::{
    Access, Way,
    link::Follower,
    marks::{Marks, Part},
    script::GO,
    tools::{SSH, not_started},
};

/// The longest script that goes on the command line of `ssh`. The open connection takes a command through a socket, and
/// on a Mac that one holds 8 KiB: `ssh` then ends with "send fds failed". A longer one goes over the input, and one line
/// of the shell there waits for it.
const SHORT: usize = 4 * 1024;
const READS_IT: &str = "exec sh -c 'IFS= read -r line; eval \"$line\"'";

/// How long a writer waits that cannot take more at the moment.
const BUSY: Duration = Duration::from_millis(1);

/// What the server says about the command.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The script is this process there, and waits for the word to begin.
    At(u32),
    NoFolder,
    /// Files are being put into place in the folder, or that stopped halfway.
    Moving,
    /// When the script started, in the server's own words.
    Born(String),
    /// The server cannot end the command after its limit, so nothing ran.
    NoLimit,
    /// The limit ended the command. Its code comes behind that.
    Late,
    /// The command ended with this code.
    Code(u8),
    /// What the server itself does while the command runs.
    Reading(String),
    /// One of the two streams has ended.
    Closed(Closed),
}

/// How far a stream has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closed {
    /// All of it arrived where it should go.
    Whole,
    /// The file did not take all of it.
    NotKept,
    /// Whoever read along went away. `ssh` then asks the server for nothing more of either stream.
    NoReader,
}

/// A script that waits for the word to begin. Dropping this ends it.
pub(crate) struct Session {
    pub(crate) carrier: Carrier,
    pub(crate) events: UnboundedReceiver<Event>,
    /// The process of the script on the server.
    pub(crate) process: u32,
    /// When that process started. Nothing when the server cannot say it.
    pub(crate) born: Option<String>,
    input: Option<File>,
    out: Sender<Sink>,
    err: Sender<Sink>,
}

/// What carries the three streams between here and the server.
pub(crate) enum Carrier {
    /// `ssh`, and what it says itself. That never stands between the lines of the command.
    Ssh(Child, Log),
    Link(Follower),
}

impl Carrier {
    /// The code that the script ended with, by the word of whatever carried it. Nothing when the connection broke.
    pub(crate) async fn ends(&mut self) -> Option<u8> {
        match self {
            Self::Ssh(child, _) => {
                let code = child.wait().await.ok()?.code()?;
                // `ssh` ends with this one itself when the connection broke.
                u8::try_from(code).ok().filter(|code| *code != 255)
            }
            Self::Link(follower) => follower.ends().await,
        }
    }

    /// Whether something that was printed can be missing, although the script said how it ended. Over a link each of
    /// the two streams comes for itself, so the one with that word can be here long before the other.
    pub(crate) fn has_lost(&self, code: Option<u8>) -> bool {
        matches!(self, Self::Link(_)) && code.is_none()
    }

    fn said(&self) -> String {
        match self {
            Self::Ssh(_, log) => {
                let bytes = std::fs::read(&log.0).unwrap_or_default();
                String::from_utf8_lossy(&bytes).into_owned()
            }
            Self::Link(follower) => follower.said(),
        }
    }
}

/// A file that goes with its session.
pub(crate) struct Log(PathBuf);

impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Where one stream goes: into its file, and to whoever reads along.
pub(crate) struct Sink {
    pub(crate) file: Option<File>,
    pub(crate) also: Option<Box<dyn Write + Send>>,
}

/// Which connection a session may take.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
    /// Only the one that is open. Without one it fails at once.
    TheOpenOne,
    /// One of its own when the open one takes no more commands at once.
    Any,
}

impl Access {
    /// Brings a script to the server, where it waits for the word to begin. Nothing of the command runs until
    /// then, so each connection that fails can be followed by the next.
    pub(crate) async fn begin(
        &self,
        secret: &str,
        script: &str,
        is_command: bool,
    ) -> Result<Session, Failed> {
        if let Way::Link(over) = &self.way {
            return self.begin_linked(over, secret, script, is_command).await;
        }
        // Before the open connection is looked at, because that one may lead to where the server was before.
        self.follow_config().await.map_err(Failed::ForGood)?;
        let begin = |over, most| self.begin_over(over, most, secret, script);
        let mut is_silent = false;
        if self.is_open() {
            match begin(Over::TheOpenOne, self.limits.answer).await {
                Err(why @ (Failed::ForGood(_) | Failed::Moving)) => return Err(why),
                Err(Failed::Silent) => is_silent = true,
                Err(Failed::Broken(_)) => {}
                Ok(session) => return Ok(session),
            }
        }
        let connected = if is_silent {
            self.replace().await
        } else {
            self.connect().await
        };
        connected.map_err(Failed::ForGood)?;
        let most = self.limits.connect + self.limits.answer;
        begin(Over::Any, most).await
    }

    /// The refusal for a script that never waited there.
    pub(crate) fn refusal(&self, failed: Failed) -> Refusal {
        match failed {
            Failed::ForGood(why) => why,
            Failed::Broken(said) => self.why(&said),
            Failed::Silent => self.why("the server took the connection and then said nothing"),
            Failed::Moving => Refusal::new(
                Cause::Busy,
                "Files are being put into their place there",
                "Try again in a moment",
            ),
        }
    }

    async fn begin_over(
        &self,
        over: Over,
        most: Duration,
        secret: &str,
        script: &str,
    ) -> Result<Session, Failed> {
        let name = format!("{}.log", &secret[..16]);
        let mut command = self.ssh();
        command.args(["-E", &name]);
        if over == Over::TheOpenOne {
            command.args(["-o", "ProxyCommand=false"]);
        }
        let is_short = script.len() <= SHORT;
        Self::remote(&mut command, if is_short { script } else { READS_IT });
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Away from the terminal: Ctrl+C is for anyrig, which then ends the command on the server.
            .process_group(0)
            .kill_on_drop(true);
        let log = Log(self.folder.join(&name));
        let mut child = command
            .spawn()
            .map_err(|e| Failed::ForGood(not_started(SSH, &e)))?;
        let streams = streams(&mut child).map_err(|e| {
            Failed::ForGood(Refusal::internal(format!(
                "The streams of ssh cannot be read: {e}"
            )))
        })?;
        if !is_short {
            let to = streams.input.try_clone();
            let mut to = to.map_err(|e| Failed::ForGood(not_started(SSH, &e)))?;
            let line = format!("{script}\n");
            // On a thread of its own, because a pipe may not hold all of it. The word to begin only follows once the
            // script has said that it is there, so nothing comes in between.
            thread::spawn(move || to.write_all(line.as_bytes()));
        }
        Session::over(streams, Carrier::Ssh(child, log), secret)
            .waits(&self.server, most)
            .await
    }
}

/// Why no script waits on the server.
pub(crate) enum Failed {
    /// Another connection would not change it.
    ForGood(Refusal),
    /// Nothing ran, because files are being put into place there.
    Moving,
    /// What carried it ended, and said this.
    Broken(String),
    /// Nothing came in time.
    Silent,
}

impl Session {
    /// A script whose streams are carried by this one.
    pub(crate) fn over(streams: Streams, carrier: Carrier, secret: &str) -> Self {
        let (say, events) = unbounded_channel();
        let marks = || Marks::new(secret);
        let (out, err) = (channel(), channel());
        let (from, also) = (streams.out, say.clone());
        let marks_of_out = marks();
        thread::spawn(move || copy(from, marks_of_out, &also, &out.1));
        let (from, marks_of_err) = (streams.err, marks());
        thread::spawn(move || copy(from, marks_of_err, &say, &err.1));
        Self {
            carrier,
            events,
            process: 0,
            born: None,
            input: Some(streams.input),
            out: out.0,
            err: err.0,
        }
    }

    /// Gives the script once it waits for the word to begin, or why it does not.
    pub(crate) async fn waits(mut self, server: &RecordId, most: Duration) -> Result<Self, Failed> {
        match timeout(most, self.first()).await {
            Err(_) => Err(Failed::Silent),
            Ok(Some(Event::At(process))) => {
                self.process = process;
                Ok(self)
            }
            Ok(Some(Event::NoFolder)) => Err(Failed::ForGood(Refusal::new(
                Cause::NoFolder,
                format!(
                    "The folder is not on server {server}, or it cannot be entered, so nothing ran"
                ),
                "Push the files again, or name a folder that is there with --cwd. Without / or ~ in front it \
                 begins in the folder of the last push",
            ))),
            Ok(Some(Event::Moving)) => Err(Failed::Moving),
            Ok(Some(Event::NoLimit)) => Err(Failed::ForGood(Refusal::new(
                Cause::Unsupported,
                format!("Server {server} cannot end a command after a limit, so nothing ran"),
                "Run it without --limit, and end it yourself: anyrig stop",
            ))),
            Ok(_) => Err(Failed::Broken(self.said())),
        }
    }

    /// The first thing that the script says, or nothing when both streams end before.
    async fn first(&mut self) -> Option<Event> {
        while let Some(event) = self.events.recv().await {
            match event {
                Event::Closed(_) => {}
                Event::Born(born) => self.born = Some(born).filter(|born| !born.is_empty()),
                event => return Some(event),
            }
        }
        None
    }

    /// Gives the word. From now on the command runs, and gets `input` when there is some.
    pub(crate) fn go(&mut self, input: Option<Box<dyn Read + Send>>, out: Sink, err: Sink) {
        let to = self.go_and_write(out, err);
        if let Some((mut from, mut to)) = input.zip(to) {
            thread::spawn(move || {
                // The command need not read all of it, so an error here says nothing.
                let _ = io::copy(&mut from, &mut to);
            });
        }
    }

    /// Gives the word, and the way to write to what runs. Its input ends when that is dropped. Nothing when the
    /// connection is gone, and then the streams end too.
    pub(crate) fn go_and_write(&mut self, out: Sink, err: Sink) -> Option<File> {
        let _ = self.out.send(out);
        let _ = self.err.send(err);
        let mut to = self.input.take()?;
        // Written here and not in a thread, so that it is on its way when this returns.
        to.write_all(GO).ok().map(|()| to)
    }

    pub(crate) fn said(&self) -> String {
        self.carrier.said()
    }
}

/// The ends of the three streams on this side.
pub(crate) struct Streams {
    pub(crate) input: File,
    pub(crate) out: File,
    pub(crate) err: File,
}

fn streams(child: &mut Child) -> io::Result<Streams> {
    let none = || io::Error::other("one is missing");
    Ok(Streams {
        input: child.stdin.take().ok_or_else(none)?.into_owned_fd()?.into(),
        out: child
            .stdout
            .take()
            .ok_or_else(none)?
            .into_owned_fd()?
            .into(),
        err: child
            .stderr
            .take()
            .ok_or_else(none)?
            .into_owned_fd()?
            .into(),
    })
}

/// Copies one stream until it ends or nobody wants more of it. What comes before the first mark is none of
/// the command's: the login on the server may say something of its own.
fn copy(mut from: File, mut marks: Marks, say: &UnboundedSender<Event>, sinks: &Receiver<Sink>) {
    let mut piece = vec![0; 64 * 1024];
    let mut sink: Option<Sink> = None;
    let (mut has_begun, mut closed) = (false, Closed::Whole);
    let mut keep = |text: &[u8]| {
        if sink.is_none() {
            sink = sinks.recv().ok();
        }
        // Without a word to begin there is nothing to keep.
        sink.as_mut()
            .is_none_or(|sink| sink.write(text, &mut closed))
    };
    'all: loop {
        let count = match from.read(&mut piece) {
            Ok(0) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
            Ok(count) => count,
        };
        for part in marks.take(&piece[..count]) {
            match part {
                Part::Mark(word) => {
                    has_begun = true;
                    if let Some(event) = Event::of(&word) {
                        let _ = say.send(event);
                    }
                }
                Part::Text(text) if has_begun && !keep(&text) => break 'all,
                Part::Text(_) => {}
            }
        }
    }
    let rest = marks.rest();
    if has_begun && !rest.is_empty() {
        keep(&rest);
    }
    // Closed first: a command that goes on writing then ends, as it would in a pipe on this computer.
    drop(from);
    let _ = say.send(Event::Closed(closed));
}

impl Event {
    fn of(word: &str) -> Option<Self> {
        let number = |text: &str| text.parse().ok();
        match word.split_once(' ') {
            Some(("at", process)) => number(process).map(Self::At),
            Some(("code", code)) => number(code)
                .and_then(|code| u8::try_from(code).ok())
                .map(Self::Code),
            Some(("h" | "s" | "g" | "e", _)) => Some(Self::Reading(word.to_owned())),
            Some(("born", born)) => Some(Self::Born(born.trim().to_owned())),
            None if word == "no-limit" => Some(Self::NoLimit),
            None if word == "late" => Some(Self::Late),
            None if word == "no-folder" => Some(Self::NoFolder),
            None if word == "moving" => Some(Self::Moving),
            _ => None,
        }
    }
}

impl Sink {
    /// False when whoever reads along has gone away. A file that takes no more, as on a full disk, is given
    /// up, and the rest still reaches the reader.
    fn write(&mut self, text: &[u8], closed: &mut Closed) -> bool {
        if let Some(file) = &mut self.file
            && file.write_all(text).is_err()
        {
            self.file = None;
            *closed = Closed::NotKept;
        }
        let Some(also) = &mut self.also else {
            return true;
        };
        let is_there = write_all(also, text).is_ok();
        if !is_there {
            *closed = Closed::NoReader;
        }
        is_there
    }
}

/// Writes all of it, also to a reader that takes it only bit by bit.
fn write_all(to: &mut Box<dyn Write + Send>, mut text: &[u8]) -> io::Result<()> {
    while !text.is_empty() {
        match to.write(text) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => text = &text[count..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(BUSY),
            Err(e) => return Err(e),
        }
    }
    to.flush()
}
