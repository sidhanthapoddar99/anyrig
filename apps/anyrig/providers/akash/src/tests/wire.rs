//! One request over HTTP and its answer, which may be cut before or after it was done.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use serde_json::Value;

use super::console::{Break, World};

pub(super) struct Asked {
    pub(super) method: String,
    pub(super) path: String,
    /// Without the question mark.
    pub(super) query: String,
    pub(super) key: Option<String>,
    pub(super) body: Value,
}

impl Asked {
    pub(super) fn field(&self, name: &str) -> Option<&str> {
        let pairs = self
            .query
            .split('&')
            .filter_map(|pair| pair.split_once('='));
        pairs
            .into_iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
    }

    fn read(stream: &TcpStream) -> Option<Self> {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let mut words = line.split(' ');
        let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
        let (mut key, mut length) = (None, 0);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).ok()?;
            let Some((name, value)) = line.trim_end().split_once(':') else {
                break;
            };
            match name.to_ascii_lowercase().as_str() {
                "x-api-key" => key = Some(value.trim().to_owned()),
                "content-length" => length = value.trim().parse().ok()?,
                _ => {}
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        Some(Self {
            method,
            path: path.to_owned(),
            query: query.to_owned(),
            key,
            body: serde_json::from_slice(&body).unwrap_or_default(),
        })
    }
}

/// Answers on a port of this computer until the test program ends.
pub(super) fn serve(world: Arc<Mutex<World>>) -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let address = listener.local_addr().expect("its address");
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // One after the other, so that the world is never asked twice at once.
            let _ = answer(&stream, &world);
        }
    });
    address
}

fn answer(mut stream: &TcpStream, world: &Mutex<World>) -> Option<()> {
    let asked = Asked::read(stream)?;
    let mut world = world.lock().ok()?;
    let (status, body) = match world.next_break(&asked) {
        // Nothing is written, so the line is cut when the stream goes.
        Some(Break::CutBefore) => return None,
        Some(Break::CutAfter) => {
            world.answer(&asked);
            return None;
        }
        Some(Break::Say(status, code)) => (
            status,
            serde_json::json!({ "error": "E", "message": code, "code": code, "type": "t" }),
        ),
        None => world.answer(&asked),
    };
    let body = body.to_string();
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(body.as_bytes()).ok()
}
