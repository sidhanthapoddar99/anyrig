//! One request over HTTP, and its answer, which may be cut or late.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    thread,
    time::Duration,
};

use serde_json::Value;

/// More than any request here holds, so that a wrong length cannot fill the memory of a test.
const MOST: usize = 64 << 20;

/// One request, taken apart.
#[derive(Clone, Debug)]
pub struct Asked {
    /// What it is about, such as `runtimes.create`. Empty when nobody here knows it.
    pub action: String,
    pub method: String,
    pub host: String,
    /// Without the query, still encoded.
    pub path: String,
    pub query: Vec<(String, String)>,
    /// The names in small letters.
    pub headers: Vec<(String, String)>,
    /// The body, where it is JSON.
    pub json: Value,
    /// The fields of the body, where it is a form.
    pub form: Vec<(String, String)>,
}

impl Asked {
    pub fn header(&self, name: &str) -> Option<&str> {
        let header = self.headers.iter().find(|(key, _)| key == name);
        header.map(|(_, value)| value.as_str())
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        let field = self.query.iter().find(|(key, _)| key == name);
        field.map(|(_, value)| value.as_str())
    }

    pub(crate) fn read(stream: &TcpStream) -> Option<Self> {
        let mut reader = BufReader::new(stream);
        let mut line = || {
            let mut line = String::new();
            let read = reader.read_line(&mut line).ok()?;
            (read > 0).then(|| line.trim_end().to_owned())
        };
        let first = line()?;
        let mut words = first.split(' ');
        let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
        let mut headers = Vec::new();
        while let Some(line) = line().filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':')?;
            headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
        }
        let header = |name: &str| {
            let header = headers.iter().find(|(key, _)| key == name);
            header.map(|(_, value)| value.clone()).unwrap_or_default()
        };
        let length = header("content-length").parse().unwrap_or(0);
        if length > MOST {
            return None;
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        Some(Self {
            action: String::new(),
            method,
            host: header("host"),
            path: path.to_owned(),
            query: parts(query),
            json: serde_json::from_slice(&body).unwrap_or_default(),
            form: match header("content-type").as_str() {
                "application/x-www-form-urlencoded" => parts(&String::from_utf8_lossy(&body)),
                _ => Vec::new(),
            },
            headers,
        })
    }
}

/// `a=1&b=%2F`, taken apart.
fn parts(text: &str) -> Vec<(String, String)> {
    let fields = text.split('&').filter_map(|part| part.split_once('='));
    fields
        .map(|(key, value)| (plain(key), plain(value)))
        .collect()
}

/// A text without the codes that stand for letters in an address.
pub(crate) fn plain(text: &str) -> String {
    let mut bytes = text.bytes();
    let mut all = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let code = [bytes.next(), bytes.next()].map(|b| char::from(b.unwrap_or(b'?')));
            let code = String::from_iter(code);
            all.push(u8::from_str_radix(&code, 16).unwrap_or(b'?'));
        } else {
            all.push(byte);
        }
    }
    String::from_utf8_lossy(&all).into_owned()
}

pub(crate) struct Whole {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
}

pub(crate) enum Answer {
    Whole(Whole),
    /// The connection ends in the middle of it.
    Half(Whole),
    Late(Duration, Whole),
    /// The connection ends without a word.
    Nothing,
}

impl Whole {
    pub(crate) fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "application/json; charset=UTF-8".to_owned())],
            body: body.to_string().into_bytes(),
        }
    }

    pub(crate) fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    #[must_use]
    pub(crate) fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn bytes(&self) -> Vec<u8> {
        let mut head = format!("HTTP/1.1 {} X\r\n", self.status);
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        // An answer with 204 has no body, and so it names no length.
        if self.status != 204 {
            head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
        }
        head.push_str("Connection: close\r\n\r\n");
        [head.as_bytes(), &self.body].concat()
    }
}

impl Answer {
    pub(crate) fn write(&self, stream: &mut TcpStream) {
        // Whoever asked may be gone by now.
        let _ = match self {
            Self::Whole(whole) => stream.write_all(&whole.bytes()),
            Self::Half(whole) => {
                let bytes = whole.bytes();
                stream.write_all(&bytes[..bytes.len() - 1 - whole.body.len() / 2])
            }
            Self::Late(by, whole) => {
                thread::sleep(*by);
                stream.write_all(&whole.bytes())
            }
            Self::Nothing => Ok(()),
        };
    }
}
