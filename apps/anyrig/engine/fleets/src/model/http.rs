//! One question to the model over its door, in plain HTTP on this computer.
//!
//! It asks in the old way without a kept connection, so an answer is whole when the other side closes it.

use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

use tokio::{net::TcpStream, time::timeout};

/// Longer than a healthy server needs, and short enough for a look at several models.
const LIMIT: Duration = Duration::from_secs(5);
/// The numbers of a large server are below that.
const MOST: usize = 4 * 1024 * 1024;

/// What the model answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) body: String,
}

/// Asks for this path on a port of this computer. Nothing when no whole answer came in time.
pub(super) async fn get(port: u16, path: &str) -> Option<Answer> {
    let asked = timeout(LIMIT, ask(port, path)).await;
    read(&asked.ok()?.ok()?)
}

async fn ask(port: u16, path: &str) -> io::Result<Vec<u8>> {
    let stream = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await?;
    let request = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nAccept: */*\r\n\r\n");
    let mut left = request.as_bytes();
    while !left.is_empty() {
        stream.writable().await?;
        match stream.try_write(left) {
            Ok(count) => left = &left[count..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    let (mut all, mut piece) = (Vec::new(), vec![0; 16 * 1024]);
    loop {
        stream.readable().await?;
        match stream.try_read(&mut piece) {
            Ok(0) => return Ok(all),
            Ok(count) => all.extend_from_slice(&piece[..count]),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if all.len() > MOST {
            return Err(io::Error::other("the answer is too long"));
        }
    }
}

fn read(bytes: &[u8]) -> Option<Answer> {
    let text = String::from_utf8_lossy(bytes);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let first = head.lines().next()?;
    let status = first.strip_prefix("HTTP/1.")?.split(' ').nth(1)?;
    Some(Answer {
        status: status.parse().ok()?,
        body: body.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_head_is_an_answer() {
        assert_eq!(read(b""), None);
        assert_eq!(read(b"HTTP/1.1 200 OK\r\nA: b\r\n"), None);
        assert_eq!(read(b"SSH-2.0-OpenSSH\r\n\r\n"), None);
        let answer = read(b"HTTP/1.1 503 Busy\r\nA: b\r\n\r\nwait").expect("an answer");
        assert_eq!((answer.status, answer.body.as_str()), (503, "wait"));
    }
}
