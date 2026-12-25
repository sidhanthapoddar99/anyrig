//! Whoever answers for the addresses that open a file in one of the fake's buckets: a small HTTP server on this
//! computer. It speaks as much HTTP as `curl` needs.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use anyrig_base::files;
use sha2::{Digest, Sha256};

use crate::{Fake, cloud::Given};

/// Answers for as long as it lives.
pub struct Links {
    port: u16,
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fake {
    /// Answers for the addresses of this cloud's files, for as long as the result lives. Without this no address can
    /// be had.
    pub fn answer_links(&self) -> Links {
        files::private_folder(&self.contents()).expect("a folder for the contents");
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        let port = listener.local_addr().expect("a port").port();
        self.with(|cloud| cloud.links_at = Some(port));
        let is_over = Arc::new(AtomicBool::new(false));
        let (fake, over) = (self.clone(), is_over.clone());
        let thread = thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if over.load(Ordering::SeqCst) {
                    return;
                }
                let fake = fake.clone();
                thread::spawn(move || fake.answer(&stream));
            }
        });
        Links {
            port,
            is_over,
            thread: Some(thread),
        }
    }

    fn answer(&self, stream: &TcpStream) -> Option<()> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let mut reader = BufReader::new(stream);
        let mut first = String::new();
        reader.read_line(&mut first).ok()?;
        let mut words = first.split(' ');
        let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
        let (mut length, mut waits, mut token) = (None, false, None);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).ok()?;
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':')?;
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse::<u64>().ok(),
                "expect" => waits = true,
                "x-fake-link" => token = Some(value.trim().to_owned()),
                _ => {}
            }
        }
        let say = |code: &str| {
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        };
        // Its header belongs to the address, as with a real one, and without it the address opens nothing.
        let given = self.given(path.trim_start_matches('/'));
        let given = given.filter(|given| token.as_ref() == Some(&given.token));
        let Some(given) = given.filter(|given| given.is_put == (method == "PUT")) else {
            say("403 Forbidden");
            return None;
        };
        if !given.is_put {
            return self.give(stream, &given).or_else(|| {
                say("404 Not Found");
                None
            });
        }
        let Some(length) = length else {
            say("411 Length Required");
            return None;
        };
        let (bytes, sha256) = given.held.clone().unwrap_or((length, None));
        if bytes != length {
            say("400 Bad Request");
            return None;
        }
        if waits {
            let mut stream = stream;
            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
        }
        let mut body = Vec::new();
        reader.take(length).read_to_end(&mut body).ok()?;
        // A line that broke gives a shorter body, and that is no file.
        if body.len() as u64 != length {
            return None;
        }
        if given.is_another
            && let Some(first) = body.first_mut()
        {
            *first ^= 1;
        }
        let is_it = |wanted: String| wanted == hex(&Sha256::digest(&body));
        if !sha256.is_none_or(is_it) {
            say("400 Bad Request");
            return None;
        }
        let content = given.token.clone();
        fs::write(self.contents().join(&content), &body).ok()?;
        self.with(|cloud| cloud.take_in(&given, length, content.clone()))
            .ok()?;
        let mut stream = stream;
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nETag: \"{content}\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        Some(())
    }

    /// What this address opens, while it still does.
    fn given(&self, token: &str) -> Option<Given> {
        self.with(|cloud| {
            let now = cloud.now;
            let mut all = cloud.given.iter();
            all.find(|one| one.token == token && one.until > now)
                .cloned()
        })
    }

    fn give(&self, mut stream: &TcpStream, given: &Given) -> Option<()> {
        let content = self.with(|cloud| {
            let bucket = cloud.stored_mut(&given.bucket).ok()?;
            let file = bucket.files.iter().find(|file| file.key == given.key)?;
            Some(file.content.clone())
        })?;
        let body = fs::read(self.contents().join(content)).ok()?;
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).ok()?;
        stream.write_all(&body).ok()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Drop for Links {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        // One more connection wakes the thread that waits for the next one.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
