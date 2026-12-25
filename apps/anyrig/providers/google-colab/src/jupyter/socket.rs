//! The WebSocket to one kernel. It says when the connection is gone, and never takes that for an end of the code.

use std::time::Duration;

use anyrig_http::Stream;
use anyrig_provider_contract::{Failure, FailureKind};
use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{
        Error, Message, Utf8Bytes, handshake::client::generate_key, http, protocol::WebSocketConfig,
    },
};

use super::session::{Address, SHORT, Session, refused};

/// A larger message closes the connection. A kernel sends its output in pieces that are far smaller.
const MOST: usize = 4 << 20;
/// How often it asks the other end for a sign. That is no work for the kernel: only the WebSocket answers.
const PING: Duration = Duration::from_secs(30);
/// After this long without any sign the connection counts as cut, although nobody closed it.
const SILENT: Duration = Duration::from_secs(90);
const SENDING: Duration = Duration::from_secs(30);

pub(super) struct Socket {
    stream: WebSocketStream<Box<dyn Stream>>,
    heard: Instant,
    ping: Instant,
}

/// Why there is no WebSocket.
enum Closed {
    /// The session answered with this status instead.
    Status(u16, Vec<u8>),
    Lost(Failure),
    /// Nobody knows any more where the session answers, so trying again does not help.
    NoDoor(Failure),
}

impl Socket {
    /// Connects to the kernel, again and again until `until`, because a new session needs a while before it
    /// takes the first connection. Nothing runs before a request goes through it, so trying again is harmless.
    /// `is_stopped` ends the waiting early, and the answer is `None` then.
    pub(super) async fn open(
        session: &Session,
        kernel: &str,
        own: &str,
        until: Instant,
        is_stopped: impl Fn() -> bool,
    ) -> Result<Option<Self>, Failure> {
        let mut pause = SHORT;
        while !is_stopped() {
            let failure = match Self::once(session, kernel, own, until).await {
                Ok(socket) => return Ok(Some(socket)),
                Err(Closed::Lost(failure)) => failure,
                Err(Closed::NoDoor(failure)) => return Err(failure),
                Err(Closed::Status(status, body)) => {
                    let failure = refused("open the way to its kernel", status, &body);
                    // Only these can mean that the session is not awake yet.
                    if !matches!(status, 502..=504) {
                        return Err(failure);
                    }
                    failure
                }
            };
            if Instant::now() + pause >= until {
                return Err(failure);
            }
            // Google is asked only once, because the answer costs one of the requests that it counts.
            if pause == SHORT {
                session.is_still_there().await?;
            }
            sleep(pause).await;
            pause = (pause * 2).min(Duration::from_secs(8));
        }
        Ok(None)
    }

    async fn once(
        session: &Session,
        kernel: &str,
        own: &str,
        until: Instant,
    ) -> Result<Self, Closed> {
        let address = session.address().await.map_err(Closed::NoDoor)?;
        match Self::connect(session, &address, kernel, own, until).await {
            Err(Closed::Status(404, _)) => {
                let address = session.renewed().await.map_err(Closed::NoDoor)?;
                Self::connect(session, &address, kernel, own, until).await
            }
            other => other,
        }
    }

    async fn connect(
        session: &Session,
        address: &Address,
        kernel: &str,
        own: &str,
        until: Instant,
    ) -> Result<Self, Closed> {
        let stream = session.open(address).await.map_err(Closed::Lost)?;
        let lost = |why: &str| Closed::Lost(cut(why));
        // Without an `Origin`, because Jupyter compares one with its own address, and this is no browser.
        let (header, token) = address.token();
        let request = http::Request::builder()
            .uri(format!(
                "wss://{}{}/api/kernels/{kernel}/channels?session_id={own}",
                address.host, address.base
            ))
            .header("Host", &address.host)
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", generate_key())
            .header("User-Agent", anyrig_http::AGENT)
            .header(header, token)
            .body(())
            .map_err(|_| lost("its address cannot be asked"))?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MOST))
            .max_frame_size(Some(MOST));
        let shaken = client_async_with_config(request, stream, Some(config));
        let left = until.saturating_duration_since(Instant::now());
        match timeout(left, shaken).await {
            Ok(Ok((stream, _))) => Ok(Self {
                stream,
                heard: Instant::now(),
                ping: Instant::now() + PING,
            }),
            Ok(Err(Error::Http(answer))) => {
                let status = answer.status().as_u16();
                Err(Closed::Status(
                    status,
                    answer.into_body().unwrap_or_default(),
                ))
            }
            Ok(Err(error)) => Err(lost(why(&error))),
            Err(_) => Err(lost("its kernel does not answer")),
        }
    }

    pub(super) async fn send(&mut self, text: String) -> Result<(), Failure> {
        self.pass(Message::text(text)).await
    }

    async fn pass(&mut self, message: Message) -> Result<(), Failure> {
        match timeout(SENDING, self.stream.send(message)).await {
            Ok(sent) => sent.map_err(|error| cut(why(&error))),
            Err(_) => Err(cut("it takes nothing any more")),
        }
    }

    /// The next message, or a failure when no more can come. It may be dropped at any time and asked again.
    pub(super) async fn next(&mut self) -> Result<Utf8Bytes, Failure> {
        loop {
            let message = tokio::select! {
                message = self.stream.next() => message,
                () = sleep_until(self.ping) => {
                    if self.heard.elapsed() > SILENT {
                        return Err(cut("nothing came for a while, not even a sign of life"));
                    }
                    self.ping = Instant::now() + PING;
                    self.pass(Message::Ping(Vec::new().into())).await?;
                    continue;
                }
            };
            self.heard = Instant::now();
            match message {
                Some(Ok(Message::Text(text))) => return Ok(text),
                Some(Ok(Message::Close(_))) | None => return Err(cut("it closed the connection")),
                // A sign of life, or a message with parts for a notebook, which this code never asks for.
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(cut(why(&error))),
            }
        }
    }

    /// Says goodbye, for the server's sake. Everything that counts has come.
    pub(super) async fn close(mut self) {
        let _ = timeout(Duration::from_secs(1), self.stream.close(None)).await;
    }
}

fn why(error: &Error) -> &'static str {
    match error {
        Error::Capacity(_) => "it sent a message that is too large",
        Error::ConnectionClosed | Error::AlreadyClosed => "it closed the connection",
        Error::Protocol(_) | Error::Utf8(_) => {
            "the connection broke, or the other end is no Jupyter"
        }
        _ => "the connection broke",
    }
}

/// The connection is gone, and the code may go on without it.
pub(super) fn cut(why: &str) -> Failure {
    let message = format!("The connection to the Colab session was cut: {why}");
    Failure::new(FailureKind::NoAnswer, message)
}
