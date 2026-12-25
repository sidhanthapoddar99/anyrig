//! One request over a connection of its own.
//!
//! No connection is kept, so it is always certain whether a request can have reached AWS: one that found no
//! connection never left this computer, and any other one may have been read.

use std::{io, net::IpAddr, sync::Arc, time::Duration};

use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Bytes, header};
use hyper_util::rt::TokioIo;
use jiff::{Timestamp, fmt::rfc2822};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, crypto::ring, pki_types::ServerName},
};

const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(60);
/// More than the largest page of any call here.
const MOST: usize = 32 << 20;
/// A build for tests asks nobody but this computer.
const ONLY_HERE: bool = cfg!(any(test, feature = "only-here"));

/// Who answers for AWS.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Aws,
    /// A stand-in, without TLS. The requests are the same, down to the name of the host in them.
    #[cfg(any(test, feature = "only-here"))]
    At(std::net::SocketAddr),
}

pub(crate) struct Request {
    pub(crate) method: &'static str,
    pub(crate) host: String,
    pub(crate) path: String,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: String,
}

pub(crate) struct Answer {
    pub(crate) status: u16,
    /// What AWS says the time is.
    pub(crate) date: Option<Timestamp>,
    pub(crate) body: String,
}

/// No answer, and what may be concluded from that.
#[derive(Debug)]
pub(crate) enum Lost {
    NeverSent(String),
    MaybeRead(String),
}

pub(crate) struct Client {
    place: Place,
    tls: tokio::sync::OnceCell<Arc<ClientConfig>>,
}

impl Client {
    pub(crate) fn new(place: Place) -> Self {
        Self {
            place,
            tls: tokio::sync::OnceCell::new(),
        }
    }

    pub(crate) async fn send(&self, request: Request) -> Result<Answer, Lost> {
        let never =
            |why: String| Lost::NeverSent(format!("{} cannot be reached: {why}", request.host));
        let stream = self.connect(&request.host);
        let stream = match timeout(CONNECT, stream).await {
            Ok(stream) => stream.map_err(never)?,
            Err(_) => return Err(never("it does not answer".to_owned())),
        };
        let host = request.host.clone();
        let lost = |why: String| Lost::MaybeRead(format!("{host} gave no whole answer: {why}"));
        match timeout(ANSWER, exchange(stream, request)).await {
            Ok(answer) => answer.map_err(lost),
            Err(_) => Err(lost("it took too long".to_owned())),
        }
    }

    async fn connect(&self, host: &str) -> Result<Box<dyn Stream>, String> {
        match self.place {
            Place::Aws if ONLY_HERE => {
                Err("this build is for tests and asks only this computer".to_owned())
            }
            Place::Aws => {
                let stream = open(TcpStream::connect((host, 443)).await)?;
                let tls = self.tls.get_or_try_init(async || trusted()).await?;
                let name = ServerName::try_from(host.to_owned()).map_err(|e| e.to_string())?;
                let stream = TlsConnector::from(tls.clone()).connect(name, stream).await;
                Ok(Box::new(stream.map_err(|e| e.to_string())?))
            }
            #[cfg(any(test, feature = "only-here"))]
            Place::At(address) => {
                if !may_reach(address.ip()) {
                    return Err(format!("{address} is not this computer"));
                }
                Ok(Box::new(open(TcpStream::connect(address).await)?))
            }
        }
    }
}

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

fn may_reach(address: IpAddr) -> bool {
    !ONLY_HERE || address.is_loopback()
}

/// The connection, once its other end is one that this build may talk to.
fn open(stream: io::Result<TcpStream>) -> Result<TcpStream, String> {
    let stream = stream.map_err(|e| e.to_string())?;
    let other = stream.peer_addr().map_err(|e| e.to_string())?;
    if may_reach(other.ip()) {
        Ok(stream)
    } else {
        Err(format!("{other} is not this computer"))
    }
}

/// The certificates that this computer trusts.
#[expect(
    deprecated,
    reason = "rustls wants aws-lc-rs for keys that a quantum computer cannot break. That is a second library \
              in C beside ring, which signs the requests, and AWS takes both"
)]
fn trusted() -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        return Err("this computer has no list of trusted certificates".to_owned());
    }
    let config = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(
        config.with_root_certificates(roots).with_no_client_auth(),
    ))
}

async fn exchange(stream: Box<dyn Stream>, request: Request) -> Result<Answer, String> {
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|e| e.to_string())?;
    let mut sent = hyper::Request::builder()
        .method(request.method)
        .uri(request.path)
        .header(header::HOST, request.host)
        .header(header::USER_AGENT, "anyrig");
    for (name, value) in request.headers {
        sent = sent.header(name, value);
    }
    let sent = sent
        .body(Full::new(Bytes::from(request.body)))
        .map_err(|e| e.to_string())?;
    let answer = async {
        let answer = sender.send_request(sent).await.map_err(|e| e.to_string())?;
        let status = answer.status().as_u16();
        let date = answer.headers().get(header::DATE);
        let date = date
            .and_then(|date| rfc2822::parse(date.to_str().ok()?).ok())
            .map(|date| date.timestamp());
        let body = Limited::new(answer.into_body(), MOST).collect().await;
        let body = body.map_err(|e| e.to_string())?.to_bytes().to_vec();
        let body = String::from_utf8(body).map_err(|_| "it is no text".to_owned())?;
        Ok(Answer { status, date, body })
    };
    // The connection works only while something waits for it, and it ends with this answer.
    let mut connection = std::pin::pin!(connection);
    let mut answer = std::pin::pin!(answer);
    tokio::select! {
        answer = &mut answer => return answer,
        ended = &mut connection => ended.map_err(|e| e.to_string())?,
    }
    answer.await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        Request {
            method: "POST",
            // A name that nobody can have, should the guard ever be gone.
            host: "ec2.invalid".to_owned(),
            path: "/".to_owned(),
            headers: Vec::new(),
            body: String::new(),
        }
    }

    #[tokio::test]
    async fn a_test_reaches_nobody_but_this_computer() {
        for place in [
            Place::Aws,
            // Addresses that belong to nobody, for the same reason.
            Place::At("192.0.2.1:80".parse().expect("an address")),
            Place::At("[2001:db8::1]:80".parse().expect("an address")),
        ] {
            let lost = Client::new(place)
                .send(request())
                .await
                .err()
                .expect("refused");
            let Lost::NeverSent(why) = lost else {
                panic!("{place:?}: {lost:?}");
            };
            assert!(why.contains("this computer"), "{place:?}: {why}");
        }
        assert!(may_reach("127.0.0.1".parse().expect("an address")));
        assert!(!may_reach("52.94.0.1".parse().expect("an address")));
    }
}
