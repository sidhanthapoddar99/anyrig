//! One request over a connection of its own, for every provider that writes its own requests.
//!
//! No connection is kept, so it is always certain whether a request can have reached the provider: one that
//! found no connection never left this computer, and any other one may have been read.

#[cfg(all(feature = "only-here", not(debug_assertions)))]
compile_error!("This build asks only this computer. It is for tests, and this is a release build");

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

/// Who asks, as a provider sees it. An honest name with a version is what lets it tell anyrig from another program.
pub const AGENT: &str = concat!("anyrig/", include_str!("../../../VERSION")).trim_ascii();
const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(60);
/// More than the largest page of any call here.
const MOST: usize = 32 << 20;
/// A build for tests asks nobody but this computer.
const ONLY_HERE: bool = cfg!(any(test, feature = "only-here"));

/// Who answers.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// The provider itself, over TLS.
    Real,
    /// A stand-in, without TLS. The requests are the same, down to the name of the host in them.
    #[cfg(any(test, feature = "only-here"))]
    At(std::net::SocketAddr),
}

/// It has no `Debug`, because a login stands in its headers.
pub struct Request {
    pub method: &'static str,
    /// Without a scheme and without a port.
    pub host: String,
    /// With the query, both encoded.
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

pub struct Answer {
    pub status: u16,
    /// What the provider says the time is.
    pub date: Option<Timestamp>,
    /// The names in small letters.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn is_good(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }

    /// The body as text, with a mark for each byte that is none.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }
}

/// No answer, and what may be concluded from that.
#[derive(Debug)]
pub enum Lost {
    NeverSent(String),
    MaybeRead(String),
}

pub struct Client {
    place: Place,
    tls: tokio::sync::OnceCell<Arc<ClientConfig>>,
}

impl Client {
    pub fn new(place: Place) -> Self {
        Self {
            place,
            tls: tokio::sync::OnceCell::new(),
        }
    }

    pub async fn send(&self, request: Request) -> Result<Answer, Lost> {
        let stream = self.open(&request.host).await?;
        let host = request.host.clone();
        let lost = |why: String| Lost::MaybeRead(format!("{host} gave no whole answer: {why}"));
        match timeout(ANSWER, exchange(stream, request)).await {
            Ok(answer) => answer.map_err(lost),
            Err(_) => Err(lost("it took too long".to_owned())),
        }
    }

    /// A connection on which nothing was said yet, for a protocol that goes on after its first request, such as
    /// a WebSocket. It reaches the same places as a request, and no others.
    pub async fn open(&self, host: &str) -> Result<Box<dyn Stream>, Lost> {
        let never = |why: String| Lost::NeverSent(format!("{host} cannot be reached: {why}"));
        match timeout(CONNECT, self.connect(host)).await {
            Ok(stream) => stream.map_err(never),
            Err(_) => Err(never("it does not answer".to_owned())),
        }
    }

    async fn connect(&self, host: &str) -> Result<Box<dyn Stream>, String> {
        match self.place {
            Place::Real if ONLY_HERE => {
                Err("this build is for tests and asks only this computer".to_owned())
            }
            Place::Real => {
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

/// A connection to whoever answers, with TLS or, to a stand-in, without.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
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
              in C beside ring, which signs requests here, and the providers take both"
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
        .header(header::USER_AGENT, AGENT);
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
        let headers = answer.headers().iter().filter_map(|(name, value)| {
            let value = value.to_str().ok()?;
            Some((name.as_str().to_owned(), value.to_owned()))
        });
        let headers = headers.collect();
        let body = Limited::new(answer.into_body(), MOST).collect().await;
        let body = body.map_err(|e| e.to_string())?.to_bytes().to_vec();
        Ok(Answer {
            status,
            date,
            headers,
            body,
        })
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
            host: "provider.invalid".to_owned(),
            path: "/".to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_test_reaches_nobody_but_this_computer() {
        for place in [
            Place::Real,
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
