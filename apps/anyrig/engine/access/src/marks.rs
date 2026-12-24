//! The marks that the script on the server sends between the text of the command: which process it is, that
//! its folder is missing, and the code it ended with.
//!
//! A mark is a zero byte, a secret made for this one run, a word, and a zero byte. The command never gets to
//! see the secret, so nothing that it prints can be taken for a mark.

/// Longer than any mark is behind its secret.
const LONGEST: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Text(Vec<u8>),
    Mark(String),
}

/// Takes the marks out of one stream, which comes in pieces of any size.
#[derive(Debug)]
pub(crate) struct Marks {
    /// What a mark begins with.
    begin: Vec<u8>,
    /// What came and may be the beginning of a mark.
    held: Vec<u8>,
}

impl Marks {
    pub(crate) fn new(secret: &str) -> Self {
        Self {
            begin: format!("\0{secret} ").into_bytes(),
            held: Vec::new(),
        }
    }

    /// Everything that is certain after this piece, in order. Text is held back only while it could still
    /// become a mark, which takes a zero byte at the least.
    pub(crate) fn take(&mut self, piece: &[u8]) -> Vec<Part> {
        self.held.extend_from_slice(piece);
        let mut parts = Vec::new();
        let mut text = Vec::new();
        loop {
            let at = self.next();
            text.extend(self.held.drain(..at));
            if self.held.len() < self.begin.len() {
                break;
            }
            let rest = &self.held[self.begin.len()..];
            if let Some(end) = rest.iter().take(LONGEST).position(|byte| *byte == 0) {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                let word = String::from_utf8_lossy(&rest[..end]).into_owned();
                parts.push(Part::Mark(word));
                self.held.drain(..=self.begin.len() + end);
            } else if rest.len() >= LONGEST {
                text.extend(self.held.drain(..1));
            } else {
                break;
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        parts
    }

    /// What was held back, once nothing more comes.
    pub(crate) fn rest(self) -> Vec<u8> {
        self.held
    }

    /// Where the next mark begins, or where it could begin when more comes.
    fn next(&self) -> usize {
        let mut from = 0;
        while let Some(zero) = self.held[from..].iter().position(|byte| *byte == 0) {
            let at = from + zero;
            let its = &self.held[at..];
            let known = its.len().min(self.begin.len());
            if its[..known] == self.begin[..known] {
                return at;
            }
            from = at + 1;
        }
        self.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text and the marks, whatever the size of the pieces.
    fn read(all: &[u8], size: usize) -> (Vec<u8>, Vec<(usize, String)>) {
        let mut marks = Marks::new("abc");
        let (mut text, mut found) = (Vec::new(), Vec::new());
        for piece in all.chunks(size) {
            for part in marks.take(piece) {
                match part {
                    Part::Text(more) => text.extend(more),
                    Part::Mark(word) => found.push((text.len(), word)),
                }
            }
        }
        text.extend(marks.rest());
        (text, found)
    }

    #[test]
    fn a_mark_is_found_in_pieces_of_any_size_and_the_text_stays_as_it_is() {
        let all = b"one\0two\0\0ab\0\0abc at 7\0three\0abc code 255\0four\0";
        for size in 1..all.len() + 1 {
            let (text, marks) = read(all, size);
            assert_eq!(text, b"one\0two\0\0ab\0threefour\0", "{size}");
            let expected = [(12, "at 7".to_owned()), (17, "code 255".to_owned())];
            assert_eq!(marks, expected, "{size}");
        }
    }

    #[test]
    fn what_only_begins_like_a_mark_is_text() {
        for all in [
            &b"\0abc "[..],
            b"\0abc this is longer than any mark could be\0",
            b"abc at 7\0",
            b"\0",
        ] {
            for size in 1..all.len() + 1 {
                assert_eq!(read(all, size), (all.to_vec(), Vec::new()), "{size}");
            }
        }
    }

    #[test]
    fn text_without_a_zero_byte_is_never_held_back() {
        let mut marks = Marks::new("abc");
        assert_eq!(marks.take(b"ab"), [Part::Text(b"ab".to_vec())]);
        assert_eq!(marks.take(b"c at"), [Part::Text(b"c at".to_vec())]);
    }
}
