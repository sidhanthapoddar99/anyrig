//! The WebSocket of a kernel, from the side of the Jupyter server.

use std::{
    io::{ErrorKind, Write},
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::{
    Error, Message, WebSocket,
    handshake::derive_accept_key,
    protocol::{Role, WebSocketConfig},
};

use crate::session::kernel::Kernel;

/// Jupyter's own limit: the average over this time, in bytes a second.
const A_SECOND: usize = 1_000_000;
const WINDOW: Duration = Duration::from_secs(3);

/// What goes wrong while code runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The connection breaks after this many messages, and the code runs on.
    CutAfter(usize),
    /// After this many messages nothing comes any more, not even an answer to a ping.
    SilentAfter(usize),
    /// Every message comes a second time as an answer to somebody else, with other words in it.
    Foreign,
    /// One message is larger than anybody should take.
    TooLarge,
    /// A text that is no message at all.
    Garbage,
    /// The server drops output that comes too fast, and says so.
    Dropped,
}

/// Everything that one connection needs.
pub(crate) struct Channels {
    pub(crate) key: String,
    pub(crate) kernel: Arc<Kernel>,
    pub(crate) trouble: Option<Trouble>,
    /// Becomes true when the session is cut off or ends.
    pub(crate) is_cut: Arc<AtomicBool>,
    pub(crate) cold: Duration,
}

/// Talks until one side goes. `note` hears every request.
pub(crate) fn serve(mut stream: TcpStream, channels: Channels, note: impl Fn(Value)) {
    thread::sleep(channels.cold);
    let accept = derive_accept_key(channels.key.as_bytes());
    let head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    let listening = channels.kernel.listen();
    let is_ready = stream.write_all(head.as_bytes()).is_ok()
        && stream
            .set_read_timeout(Some(Duration::from_millis(5)))
            .is_ok();
    if !is_ready {
        return;
    }
    let config = WebSocketConfig::default()
        .max_message_size(None)
        .max_frame_size(None);
    let mut line = Line {
        socket: WebSocket::from_raw_socket(stream, Role::Server, Some(config)),
        trouble: channels.trouble.clone(),
        sent: 0,
        printed: Vec::new(),
    };
    while !channels.is_cut.load(Ordering::Acquire) {
        if line.is_silent() {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        if line.pass_on(&listening.said).is_err() {
            return;
        }
        match line.socket.read() {
            Ok(Message::Text(text)) => {
                let request: Value = serde_json::from_str(&text).unwrap_or_default();
                let is_run = request["channel"] == "shell"
                    && request["header"]["msg_type"] == "execute_request";
                note(request.clone());
                if is_run {
                    channels.kernel.execute(&request);
                }
            }
            Ok(Message::Close(_)) => return,
            Ok(_) => {}
            Err(Error::Io(why))
                if matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
    }
}

struct Line {
    socket: WebSocket<TcpStream>,
    trouble: Option<Trouble>,
    sent: usize,
    /// What went out in the last seconds, as the length of each text and its time.
    printed: Vec<(Instant, usize)>,
}

/// The connection is over.
struct Over;

impl Line {
    fn is_silent(&self) -> bool {
        matches!(self.trouble, Some(Trouble::SilentAfter(most)) if self.sent >= most)
    }

    /// Sends what the kernel said since the last time.
    fn pass_on(&mut self, said: &Receiver<String>) -> Result<(), Over> {
        loop {
            let text = match said.try_recv() {
                Ok(text) => text,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(Over),
            };
            let is_dropped = is_output(&text)
                && (self.trouble == Some(Trouble::Dropped) || self.is_too_fast(&text));
            match self.trouble {
                Some(Trouble::CutAfter(most)) if self.sent >= most => return Err(Over),
                Some(Trouble::SilentAfter(most)) if self.sent >= most => return Ok(()),
                Some(Trouble::Foreign) => self.send(of_another(&text))?,
                Some(Trouble::TooLarge) => self.send(" ".repeat(5 << 20))?,
                Some(Trouble::Garbage) => self.send("<html>Sign in</html>".to_owned())?,
                _ if is_dropped => {
                    self.send(dropped(&text))?;
                    continue;
                }
                _ => {}
            }
            self.send(text)?;
        }
    }

    /// Whether the kernel printed more than the server passes on. Only the text counts, because this kernel sends
    /// each small write alone and a real one gathers them.
    fn is_too_fast(&mut self, text: &str) -> bool {
        let message: Value = serde_json::from_str(text).unwrap_or_default();
        let length = message["content"]["text"].to_string().len();
        self.printed.retain(|(since, _)| since.elapsed() < WINDOW);
        self.printed.push((Instant::now(), length));
        let all: usize = self.printed.iter().map(|(_, length)| length).sum();
        all as u128 > A_SECOND as u128 * u128::from(WINDOW.as_secs())
    }

    fn send(&mut self, text: String) -> Result<(), Over> {
        self.sent += 1;
        self.socket.send(Message::text(text)).map_err(|_| Over)
    }
}

/// The same message as an answer to a request that nobody here sent. One that took it for its own would end too
/// early and show a foreign text.
fn of_another(text: &str) -> String {
    let mut message: Value = serde_json::from_str(text).unwrap_or_default();
    message["parent_header"] = json!({ "msg_id": "of-somebody-else" });
    if message["header"]["msg_type"] == "stream" {
        message["content"]["text"] = json!("a foreign text\n");
    }
    message.to_string()
}

fn is_output(text: &str) -> bool {
    let message: Value = serde_json::from_str(text).unwrap_or_default();
    message["header"]["msg_type"] == "stream"
}

/// What the Jupyter server sends in place of output that it drops.
fn dropped(text: &str) -> String {
    let mut message: Value = serde_json::from_str(text).unwrap_or_default();
    let why =
        "IOPub data rate exceeded.\nThe Jupyter server will temporarily stop sending output\n";
    message["content"] = json!({ "name": "stderr", "text": why });
    message.to_string()
}
