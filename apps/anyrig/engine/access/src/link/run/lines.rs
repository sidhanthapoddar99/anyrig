//! What one call that follows a script prints, taken apart: each piece with its stream and its place, so that a
//! connection that breaks loses nothing and brings nothing twice. All of it is hostile until it was checked here.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use tokio::sync::{mpsc::UnboundedSender, oneshot};

/// Longer than any line that the code there prints.
const LONGEST_LINE: usize = 128 * 1024;
/// The most that one piece holds.
const PIECE: usize = 48 * 1024;
/// How much one call prints before the next one begins. Until then all of it can wait here in memory.
pub(super) const MOST: usize = 16 * 1024 * 1024;
/// The code there looks at the sum only now and then, so a call can bring this much more.
const OVER: usize = 2 * 1024 * 1024;
/// How many bytes of a stream one file there holds, and how many such files of a stream one call names at most.
pub(super) const FILE: u64 = 8 * 1024 * 1024;
const FILES: usize = 8;

/// How far both streams have been fetched.
pub(super) type Places = [u64; 2];

/// Something for whoever takes the two streams here.
pub(super) enum Item {
    Text(usize, Vec<u8>),
    /// Answered once everything before it has been taken, so that a slow reader slows the machine down.
    Taken(oneshot::Sender<()>),
}

/// A part of a stream that lies there in a file, because it is too much to be printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Far {
    pub(super) which: usize,
    pub(super) place: u64,
    pub(super) size: u64,
}

/// Why a call that follows a script ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stopped {
    /// There is more to fetch, and these files first.
    More(Vec<Far>),
    /// The script has ended with this code, and all that it printed is here.
    Code(u8),
}

const MISSING: &str = "a part of what it printed is missing";

/// Takes the lines of one call apart.
pub(super) struct Lines<'l> {
    held: Vec<u8>,
    places: &'l mut Places,
    to: &'l UnboundedSender<Item>,
    /// How much this call has printed.
    sum: usize,
    far: Vec<Far>,
    pub(super) end: Option<Stopped>,
}

impl<'l> Lines<'l> {
    pub(super) fn new(places: &'l mut Places, to: &'l UnboundedSender<Item>) -> Self {
        Self {
            held: Vec::new(),
            places,
            to,
            sum: 0,
            far: Vec::new(),
            end: None,
        }
    }

    pub(super) fn take(&mut self, piece: &[u8]) -> Result<(), &'static str> {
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
            [Value::String(word)] if word == "more" => {
                self.end = Some(Stopped::More(std::mem::take(&mut self.far)));
            }
            [Value::String(word), code] if word == "code" => {
                let code = code.as_u64().and_then(|code| u8::try_from(code).ok());
                self.end = Some(Stopped::Code(code.ok_or(STRANGE)?));
            }
            [Value::String(word), which, place, size] if word == "file" => {
                let which = stream(which).ok_or(STRANGE)?;
                self.name(which, place.as_u64(), size.as_u64())?;
            }
            [which, place, Value::String(text)] => {
                let which = stream(which).ok_or(STRANGE)?;
                let text = STANDARD.decode(text).map_err(|_| STRANGE)?;
                if text.is_empty() || text.len() > PIECE {
                    return Err(STRANGE);
                }
                // A piece at another place would leave a hole, or bring something twice.
                let is_next = self.far.iter().all(|far| far.which != which);
                if !is_next || place.as_u64() != Some(self.places[which]) {
                    return Err(MISSING);
                }
                // Nobody has taken it yet, so a machine that prints on and on would fill the memory here.
                self.sum += text.len();
                if self.sum > MOST + OVER {
                    return Err("it is more than was asked for");
                }
                self.places[which] += text.len() as u64;
                let _ = self.to.send(Item::Text(which, text));
            }
            _ => return Err(STRANGE),
        }
        Ok(())
    }

    /// Notes a file of a stream. It has to go on where the stream stands, and to be no larger than a file there is.
    fn name(
        &mut self,
        which: usize,
        place: Option<u64>,
        size: Option<u64>,
    ) -> Result<(), &'static str> {
        let its = || self.far.iter().filter(|far| far.which == which);
        let next = its()
            .next_back()
            .map_or(self.places[which], |far| far.place + far.size);
        let place = place.filter(|place| *place == next).ok_or(MISSING)?;
        let left = FILE - place % FILE;
        let size = size.filter(|size| (1..=left).contains(size));
        let size = size.filter(|_| its().count() < FILES);
        let size = size.ok_or("one of its files is too large")?;
        self.far.push(Far { which, place, size });
        Ok(())
    }
}

fn stream(which: &Value) -> Option<usize> {
    let which = usize::try_from(which.as_u64()?).ok()?;
    (which < 2).then_some(which)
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
        let mut lines = Lines::new(&mut places, &to);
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

    /// Whatever the machine names is read from it, so it can neither skip anything nor make the reading endless.
    #[test]
    fn a_file_goes_on_where_the_stream_stands_and_is_never_too_large() {
        let far = |place: u64, size: u64| format!("[\"file\", 0, {place}, {size}]\n");
        let more = "[\"more\"]\n";
        let all = [&line(0, 0, b"ab"), &far(2, FILE - 2), &far(FILE, 5), more].concat();
        let named = [(2, FILE - 2), (FILE, 5)];
        let named = named.map(|(place, size)| Far {
            which: 0,
            place,
            size,
        });
        // Nothing of a file counts as fetched before it was read.
        let expected = (b"ab".to_vec(), [2, 0], Some(Stopped::More(named.to_vec())));
        assert_eq!(read(&all, 7), Ok(expected));
        let many: String = (0..=FILES as u64).map(|at| far(at * FILE, FILE)).collect();
        for bad in [
            far(1, 5),
            far(0, 0),
            far(0, FILE + 1),
            far(0, 5) + &far(0, 5),
            far(0, 5) + &line(0, 0, b"ab"),
            many,
        ] {
            assert!(read(&(bad.clone() + more), 7).is_err(), "{bad:.60}");
        }
    }

    #[test]
    fn a_machine_that_prints_on_and_on_is_cut_off() {
        let piece = [7; PIECE];
        let all: String = (0..=(MOST + OVER) / PIECE)
            .map(|at| line(0, (at * PIECE) as u64, &piece))
            .collect();
        assert!(read(&all, 1 << 20).is_err());
    }
}
