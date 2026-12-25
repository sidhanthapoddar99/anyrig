//! One script on a machine that no ssh reaches, from its start to its code. It takes the place of `ssh` in a
//! [`Session`], and everything above that is the same for both.

use std::{
    fs::File,
    io,
    os::fd::OwnedFd,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyrig_base::random;
use anyrig_provider_contract::link::{FOLDER, INBOX, Part};
use anyrig_types::cause::Refusal;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::{
    net::unix::pipe,
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::{
    BOTH, Over,
    call::{ask, code, strange},
    contact::END,
    feed::feed,
    follow::{Item, Places, Stopped, WAITS, follow, hand_on},
};
use crate::{
    Access,
    session::{Carrier, Failed, Session, Streams},
};

const RUN: &str = include_str!("run.py");
/// How much one call fetches before the next one begins. Until then all of it can wait here in memory.
const MOST: usize = 16 * 1024 * 1024;
/// How long a script is followed again and again while the connection stays broken.
const LONGEST: Duration = Duration::from_mins(2);
/// What a step may print that runs beside a command.
const ASIDE: usize = 64 * 1024;

/// Fetches the streams of one script. When this is dropped, nobody reads them any more, and the script gets to
/// know that as it would over ssh.
pub(crate) struct Follower {
    task: JoinHandle<Option<u8>>,
    said: Arc<Mutex<String>>,
    _here: oneshot::Sender<()>,
}

impl Follower {
    /// The code that the script ended with. Nothing when the connection broke for good.
    pub(crate) async fn ends(&mut self) -> Option<u8> {
        (&mut self.task).await.ok().flatten()
    }

    pub(crate) fn said(&self) -> String {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        said.clone()
    }
}

/// The script and the ends of its streams on this side.
struct Carried {
    over: Arc<Over>,
    /// The folder of this run there.
    there: String,
    /// The folder there that takes the files which this side sends for it.
    inbox: String,
    input: Option<pipe::Receiver>,
    out: [Option<pipe::Sender>; 2],
    said: Arc<Mutex<String>>,
}

impl Access {
    /// Brings a script to the machine, where it waits for the word to begin. Nothing of it runs until then, so one
    /// that gave no answer is followed by another under a new name.
    pub(crate) async fn begin_linked(
        &self,
        over: &Arc<Over>,
        secret: &str,
        script: &str,
        is_command: bool,
    ) -> Result<Session, Failed> {
        let first = self.try_to_begin(over, secret, script, is_command).await;
        match first {
            Err(Failed::Broken(_) | Failed::Silent) => {
                self.try_to_begin(over, secret, script, is_command).await
            }
            other => other,
        }
    }

    async fn try_to_begin(
        &self,
        over: &Arc<Over>,
        secret: &str,
        script: &str,
        is_command: bool,
    ) -> Result<Session, Failed> {
        let name = random::bytes::<8>().map_err(Failed::ForGood)?;
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let there = format!("{}/runs/{name}", over.folder);
        // It stands beside anyrig's own folder and has a name that everybody sees. Jupyter's own server, for one,
        // takes and shows no file in a folder whose name begins with a dot, unless somebody has set it otherwise.
        let start = over.folder.strip_suffix(FOLDER).unwrap_or(&over.folder);
        let inbox = format!("{start}{INBOX}/{name}");
        // What stays beside the script looks after the end meanwhile.
        let end = (END, [over.server.as_str(), &over.folder, over.inside.end]);
        let words = (
            &over.folder,
            &inbox,
            &name,
            script,
            is_command,
            end,
            format!("{BOTH}\n{RUN}"),
        );
        let begin = code(RUN, "begin", &words).map_err(Failed::ForGood)?;
        let first = code("", "follow", &(&there, [0, 0], MOST, true)).map_err(Failed::ForGood)?;
        // The second call only adds its last line, because the functions are there by then.
        let first = first.lines().last().unwrap_or_default().to_owned();
        let begin = format!("{begin}{first}\n");

        let cannot = |e: io::Error| {
            Failed::ForGood(Refusal::internal(format!("A stream cannot be made: {e}")))
        };
        let (from_here, input) = io::pipe().map_err(cannot)?;
        let (out, to_out) = io::pipe().map_err(cannot)?;
        let (err, to_err) = io::pipe().map_err(cannot)?;
        let sender = |pipe: io::PipeWriter| pipe::Sender::from_owned_fd(OwnedFd::from(pipe));
        let said = Arc::new(Mutex::new(String::new()));
        let carried = Carried {
            over: over.clone(),
            there,
            inbox,
            input: Some(pipe::Receiver::from_owned_fd(OwnedFd::from(from_here)).map_err(cannot)?),
            out: [
                Some(sender(to_out).map_err(cannot)?),
                Some(sender(to_err).map_err(cannot)?),
            ],
            said: said.clone(),
        };
        let (here, gone) = oneshot::channel();
        let task = tokio::spawn(carried.carry(begin, gone));
        let streams = Streams {
            input: File::from(OwnedFd::from(input)),
            out: File::from(OwnedFd::from(out)),
            err: File::from(OwnedFd::from(err)),
        };
        let follower = Follower {
            task,
            said,
            _here: here,
        };
        let session = Session::over(streams, Carrier::Link(follower), secret);
        session.waits(&self.server, super::ANSWER).await
    }

    /// Runs one script to its end beside everything else, and gives what it printed. Nothing when it went wrong.
    pub(crate) async fn linked_aside(
        &self,
        over: &Over,
        script: &str,
        most: Duration,
    ) -> Result<String, Refusal> {
        let code = code(RUN, "aside", &(script, most.as_secs(), ASIDE))?;
        let said = ask(&over.link, &over.server, &code, super::ANSWER + most).await?;
        let line = said.trim_ascii().rsplit(|byte| *byte == b'\n').next();
        let read: Option<(i32, String)> = serde_json::from_slice(line.unwrap_or_default()).ok();
        let text = read
            .filter(|(code, _)| *code == 0)
            .and_then(|(_, text)| STANDARD.decode(text).ok());
        let text = text.ok_or_else(|| strange(&over.server, "it is not what the code prints"))?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}

impl Carried {
    /// Follows the script until it has ended, and feeds it meanwhile.
    async fn carry(mut self, begin: String, gone: oneshot::Receiver<()>) -> Option<u8> {
        let (to, from) = mpsc::unbounded_channel();
        let (left, has_left) = watch::channel(false);
        let out = std::mem::take(&mut self.out);
        let input = self.input.take()?;
        let handing_on = hand_on(from, out, &left);
        let following = self.follow_all(&begin, &to);
        let feeding = async {
            if let Err(why) = feed(&self.over, &self.inbox, input).await {
                self.say(why);
                return;
            }
            std::future::pending::<()>().await;
        };
        // Whoever read along went away. The script then ends as it would in a pipe on this computer.
        let closing = async {
            let mut has_left = has_left;
            if has_left.wait_for(|left| *left).await.is_ok() {
                self.close().await;
            }
            std::future::pending::<()>().await;
        };
        tokio::select! {
            code = following => return code,
            () = feeding => {}
            // It only ends with `to`, which lives as long as this.
            () = handing_on => {}
            () = closing => {}
            _ = gone => {}
        }
        let _ = timeout(Duration::from_secs(10), self.close()).await;
        None
    }

    async fn follow_all(&self, begin: &str, to: &mpsc::UnboundedSender<Item>) -> Option<u8> {
        let mut places: Places = [0, 0];
        match follow(&self.over, begin, &mut places, to).await {
            Ok(Stopped::Code(code)) => {
                taken(to).await;
                return Some(code);
            }
            Ok(Stopped::More) => {}
            // Nobody has heard yet that the script waits, so another one may take its place.
            Err(why) => {
                self.say(why);
                return None;
            }
        }
        let (mut since, mut waits) = (Instant::now(), WAITS.into_iter());
        loop {
            taken(to).await;
            let before = places;
            let code = code(RUN, "follow", &(&self.there, places, MOST, false)).ok()?;
            match follow(&self.over, &code, &mut places, to).await {
                Ok(Stopped::Code(code)) => {
                    taken(to).await;
                    return Some(code);
                }
                Ok(Stopped::More) => (since, waits) = (Instant::now(), WAITS.into_iter()),
                Err(why) => {
                    self.say(why);
                    if places != before {
                        (since, waits) = (Instant::now(), WAITS.into_iter());
                    }
                    if since.elapsed() > LONGEST {
                        return None;
                    }
                    sleep(waits.next().unwrap_or(WAITS[WAITS.len() - 1])).await;
                }
            }
        }
    }

    /// Tells the machine that nobody reads along any more.
    async fn close(&self) {
        let path = format!("{}/closed", self.inbox);
        for wait in WAITS {
            if self
                .over
                .link
                .put(&path, Part::Whole, b"closed")
                .await
                .is_ok()
            {
                return;
            }
            sleep(wait).await;
        }
    }

    fn say(&self, why: String) {
        *self.said.lock().unwrap_or_else(PoisonError::into_inner) = why;
    }
}

/// Waits until everything so far has reached whoever reads it.
async fn taken(to: &mpsc::UnboundedSender<Item>) {
    let (done, is_done) = oneshot::channel();
    if to.send(Item::Taken(done)).is_ok() {
        let _ = is_done.await;
    }
}
