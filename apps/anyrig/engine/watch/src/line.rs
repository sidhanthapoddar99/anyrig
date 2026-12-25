//! How the other programs of a home talk to its service: one line of JSON each way over a socket in the home.
//!
//! The folder of that socket is open to nobody else, and whoever still gets there as another user is not
//! answered. An older or a newer anyrig may be at the other end, so `hello` and `stop` stay as they are.

use std::{
    fs, io,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::MetadataExt, net},
    path::PathBuf,
    time::Duration,
};

use anyrig_base::home::Home;
use anyrig_types::cause::{Cause, Refusal};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::{mpsc, oneshot},
    time::timeout,
};

/// No line is longer.
const MOST: u64 = 64 * 1024;
/// How long the other side may take for its line.
const LISTENS: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum Ask {
    /// Whether it is there. It stays for a while longer.
    Hello,
    /// To look at every open server now.
    Look,
    /// To finish what a page asked for, and to stop.
    Stop,
    /// To serve the web page.
    Page(OpenPage),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenPage {
    /// The folder whose project file is in force on the page.
    pub folder: Option<PathBuf>,
    /// Any free port when there is none.
    pub port: Option<u16>,
}

/// Where the page answers, and the key for one browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub port: u16,
    pub key: String,
    /// What a person should know, such as that the page stays in another folder.
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub version: String,
    pub process: u32,
    /// What is still at work, when it was asked to stop.
    #[serde(default)]
    pub waits: Vec<String>,
    #[serde(default)]
    pub page: Option<Opened>,
}

/// Asks the service of this home, and waits for the answer up to `most`. Nothing when nobody answers.
pub fn ask(home: &Home, ask: &Ask, most: Duration) -> Option<Result<Said, Refusal>> {
    let talk = || -> io::Result<Vec<u8>> {
        let mut stream = net::UnixStream::connect(home.service_socket())?;
        stream.set_read_timeout(Some(most))?;
        stream.set_write_timeout(Some(most))?;
        let mut line = serde_json::to_vec(ask)?;
        line.push(b'\n');
        stream.write_all(&line)?;
        let mut answer = Vec::new();
        BufReader::new(stream.take(MOST)).read_until(b'\n', &mut answer)?;
        Ok(answer)
    };
    let answer = talk().ok().filter(|answer| !answer.is_empty())?;
    Some(serde_json::from_slice(&answer).unwrap_or_else(|_| {
        Err(Refusal::new(
            Cause::Unsupported,
            "The background service is of another version and did not understand this",
            "Stop it, then try again: anyrig service stop",
        ))
    }))
}

/// A question that waits for its answer.
pub(crate) type Asked = (Ask, oneshot::Sender<Result<Said, Refusal>>);

/// The socket, for as long as this lives.
pub(crate) struct Line {
    path: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.task.abort();
        let _ = fs::remove_file(&self.path);
    }
}

impl Line {
    /// Listens, and hands each question on. Only the holder of the service's lock may call this, because it
    /// removes the socket that a killed one has left.
    pub(crate) fn open(home: &Home, asks: mpsc::Sender<Asked>) -> Result<Self, Refusal> {
        let path = home.service_socket();
        let _ = fs::remove_file(&path);
        let listener = UnixListener::bind(&path).map_err(|e| {
            Refusal::new(
                Cause::Home,
                format!(
                    "The background service cannot listen at {}: {e}",
                    path.display()
                ),
                "Use a home with a shorter path, on a disk of this computer",
            )
        })?;
        let owner = fs::metadata(&path).map(|socket| socket.uid()).ok();
        let task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let peer = stream.peer_cred().map(|peer| peer.uid()).ok();
                        if peer.is_some() && peer == owner {
                            tokio::spawn(answer(stream, asks.clone()));
                        }
                    }
                    // Such as too many open files. It passes.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        });
        Ok(Self { path, task })
    }
}

async fn answer(mut stream: UnixStream, asks: mpsc::Sender<Asked>) {
    let mut line = Vec::new();
    let mut reader = tokio::io::BufReader::new((&mut stream).take(MOST));
    if !matches!(
        timeout(LISTENS, reader.read_until(b'\n', &mut line)).await,
        Ok(Ok(1..))
    ) {
        return;
    }
    let said = match serde_json::from_slice(&line) {
        Ok(ask) => {
            let (say, said) = oneshot::channel();
            if asks.send((ask, say)).await.is_err() {
                return;
            }
            let Ok(said) = said.await else { return };
            said
        }
        Err(_) => Err(Refusal::new(
            Cause::Unsupported,
            "The background service does not know this question. It is of another version",
            "Stop it, then try again: anyrig service stop",
        )),
    };
    if let Ok(mut line) = serde_json::to_vec(&said) {
        line.push(b'\n');
        let _ = timeout(LISTENS, stream.write_all(&line)).await;
    }
}
