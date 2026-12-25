//! What comes out of a script: each piece with its stream and its place, so that a connection that breaks loses
//! nothing and brings nothing twice.

use std::{io, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use tokio::{
    net::unix::pipe,
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender},
        oneshot, watch,
    },
    time::{Instant, sleep_until},
};

use super::{Over, call::told};

/// How long to wait before the next try, one after another.
pub(super) const WAITS: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// The machine says something at least every five seconds. After this long without a word the connection is dead.
const SILENT: Duration = Duration::from_mins(1);
/// Longer than any line that the code there prints.
const LONGEST_LINE: usize = 128 * 1024;
/// The most that one piece holds.
const PIECE: usize = 48 * 1024;

/// How far both streams have been fetched.
pub(super) type Places = [u64; 2];

/// Something for whoever takes the two streams here.
pub(super) enum Item {
    Text(usize, Vec<u8>),
    /// Answered once everything before it has been taken, so that a slow reader slows the machine down.
    Taken(oneshot::Sender<()>),
}

/// Why a call that follows a script ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stopped {
    /// There is more to fetch.
    More,
    /// The script has ended with this code, and all that it printed is here.
    Code(u8),
}

/// Takes the lines of one call apart.
struct Lines<'l> {
    held: Vec<u8>,
    places: &'l mut Places,
    to: &'l UnboundedSender<Item>,
    end: Option<Stopped>,
}

impl Lines<'_> {
    fn take(&mut self, piece: &[u8]) -> Result<(), &'static str> {
        self.held.extend_from_slice(piece);
        while let Some(at) = self.held.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.held.drain(..=at).collect();
            self.line(&line)?;
        }
        if self.held.len() > LONGEST_LINE {
            return Err("one of its lines is much too long");
        }
        Ok(())
    }

    fn line(&mut self, line: &[u8]) -> Result<(), &'static str> {
        const STRANGE: &str = "one of its lines is not what the code prints";
        let words: Vec<Value> = serde_json::from_slice(line).map_err(|_| STRANGE)?;
        if self.end.is_some() {
            return Err("it went on after its end");
        }
        match words.as_slice() {
            [Value::String(word)] if word == "still" => {}
            [Value::String(word)] if word == "more" => self.end = Some(Stopped::More),
            [Value::String(word), code] if word == "code" => {
                let code = code.as_u64().and_then(|code| u8::try_from(code).ok());
                self.end = Some(Stopped::Code(code.ok_or(STRANGE)?));
            }
            [which, place, Value::String(text)] => {
                let which = which.as_u64().and_then(|which| usize::try_from(which).ok());
                let which = which.filter(|which| *which < 2).ok_or(STRANGE)?;
                let text = STANDARD.decode(text).map_err(|_| STRANGE)?;
                if text.is_empty() || text.len() > PIECE {
                    return Err(STRANGE);
                }
                // A piece at another place would leave a hole, or bring something twice.
                if place.as_u64() != Some(self.places[which]) {
                    return Err("a part of what it printed is missing");
                }
                self.places[which] += text.len() as u64;
                let _ = self.to.send(Item::Text(which, text));
            }
            _ => return Err(STRANGE),
        }
        Ok(())
    }
}

/// Runs one call that follows a script, and hands on what comes. `places` says afterwards how far it came, also
/// when it broke.
pub(super) async fn follow(
    over: &Over,
    code: &str,
    places: &mut Places,
    to: &UnboundedSender<Item>,
) -> Result<Stopped, String> {
    let mut lines = Lines {
        held: Vec::new(),
        places,
        to,
        end: None,
    };
    let (heard, last) = watch::channel((Instant::now(), None));
    let outcome = {
        let mut take = |piece: &[u8]| {
            let bad = heard.borrow().1.or_else(|| lines.take(piece).err());
            heard.send_replace((Instant::now(), bad));
        };
        let silent = async {
            let mut last = last;
            loop {
                let (at, bad) = *last.borrow_and_update();
                if let Some(bad) = bad {
                    return format!("its answer makes no sense: {bad}");
                }
                tokio::select! {
                    () = sleep_until(at + SILENT) => return "the connection went silent".to_owned(),
                    changed = last.changed() => if changed.is_err() { std::future::pending::<()>().await },
                }
            }
        };
        tokio::select! {
            outcome = over.link.code(code, &mut take) => outcome,
            why = silent => return Err(why),
        }
    };
    if let Some(bad) = heard.borrow().1 {
        return Err(format!("its answer makes no sense: {bad}"));
    }
    match (outcome, lines.end.take()) {
        (_, Some(end)) => Ok(end),
        (Err(failure), None) => Err(failure.message),
        (Ok(outcome), None) => Err(told(&outcome)),
    }
}

/// Writes both streams into their pipes. When nobody reads one of them any more it says so once, and drops the rest.
pub(super) async fn hand_on(
    mut from: UnboundedReceiver<Item>,
    mut pipes: [Option<pipe::Sender>; 2],
    left: &watch::Sender<bool>,
) {
    while let Some(item) = from.recv().await {
        match item {
            Item::Text(which, text) => {
                if let Some(pipe) = &mut pipes[which]
                    && write_all(pipe, &text).await.is_err()
                {
                    pipes[which] = None;
                    left.send_replace(true);
                }
            }
            Item::Taken(done) => {
                let _ = done.send(());
            }
        }
    }
}

async fn write_all(to: &pipe::Sender, mut text: &[u8]) -> io::Result<()> {
    while !text.is_empty() {
        to.writable().await?;
        match to.try_write(text) {
            Ok(size) => text = &text[size..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(which: usize, place: u64, text: &[u8]) -> String {
        format!("[{which}, {place}, \"{}\"]\n", STANDARD.encode(text))
    }

    fn read(all: &str, size: usize) -> Result<(Vec<u8>, Places, Option<Stopped>), &'static str> {
        let (to, mut from) = tokio::sync::mpsc::unbounded_channel();
        let mut places = [0, 0];
        let mut lines = Lines {
            held: Vec::new(),
            places: &mut places,
            to: &to,
            end: None,
        };
        for piece in all.as_bytes().chunks(size) {
            lines.take(piece)?;
        }
        let end = lines.end.take();
        let mut text = Vec::new();
        while let Ok(Item::Text(_, more)) = from.try_recv() {
            text.extend(more);
        }
        Ok((text, places, end))
    }

    #[test]
    fn every_byte_arrives_in_pieces_of_any_size() {
        let all = [line(0, 0, b"a\0\xff"), line(1, 0, b"b"), line(0, 3, b"c")].concat();
        let all = format!("[\"still\"]\n{all}[\"code\", 7]\n");
        for size in 1..all.len() {
            let expected = (b"a\0\xffbc".to_vec(), [4, 1], Some(Stopped::Code(7)));
            assert_eq!(read(&all, size), Ok(expected), "{size}");
        }
    }

    #[test]
    fn a_hole_and_anything_else_that_does_not_fit_is_no_answer() {
        for all in [
            line(0, 1, b"a"),
            line(0, 0, b"a") + &line(0, 0, b"a"),
            line(2, 0, b"a"),
            line(0, 0, b""),
            "[\"code\", 256]\n".to_owned(),
            "[\"code\", 0]\n".to_owned() + &line(0, 0, b"a"),
            "hello\n".to_owned(),
            "x".repeat(LONGEST_LINE + 1),
        ] {
            assert!(read(&all, 7).is_err(), "{all:.60}");
        }
    }
}
