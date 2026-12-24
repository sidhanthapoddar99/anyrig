//! Asks the terminal for the colour of its background.

use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::read,
    stdio::stdin,
};

use crate::theme::Ground;

/// How long an answer may take. A terminal that does not know the first question answers the second one at
/// once, so only one that knows neither makes a person wait this long.
const MOST: Duration = Duration::from_millis(400);

/// Which background it is, and then which terminal, because every terminal answers that.
const QUESTION: &[u8] = b"\x1b]11;?\x1b\\\x1b[c";

pub(super) fn ask() -> Option<Ground> {
    let mut out = io::stdout();
    out.write_all(QUESTION).and_then(|()| out.flush()).ok()?;
    let end = Instant::now() + MOST;
    let mut answer = Vec::new();
    while !is_whole(&answer) {
        let left = end.checked_duration_since(Instant::now())?;
        let left = Timespec::try_from(left).ok()?;
        let input = stdin();
        let mut wait = [PollFd::new(&input, PollFlags::IN)];
        if poll(&mut wait, Some(&left)).ok()? == 0 {
            break;
        }
        let mut some = [0_u8; 256];
        match read(input, &mut some).ok()? {
            0 => break,
            count => answer.extend_from_slice(&some[..count]),
        }
    }
    ground(&String::from_utf8_lossy(&answer))
}

/// Whether the answer to the second question is there: `ESC [ ? … c`.
fn is_whole(answer: &[u8]) -> bool {
    let start = answer.windows(3).position(|part| part == b"\x1b[?");
    start.is_some_and(|start| answer[start..].contains(&b'c'))
}

/// Reads `rgb:ffff/ffff/ffff`, with one to four digits for each colour.
fn ground(answer: &str) -> Option<Ground> {
    let (_, colors) = answer.split_once("]11;rgb")?;
    let (_, colors) = colors.split_once(':')?;
    let mut parts = colors.split('/').map(|part| {
        let digits: String = part.chars().take_while(char::is_ascii_hexdigit).collect();
        let most = 16_u32.checked_pow(u32::try_from(digits.len()).ok()?)? - 1;
        let value = u32::from_str_radix(&digits, 16).ok()?;
        Some(f64::from(value) / f64::from(most))
    });
    let mut next = || parts.next().flatten();
    let (red, green, blue) = (next()?, next()?, next()?);
    let light = 0.299 * red + 0.587 * green + 0.114 * blue;
    Some(if light > 0.5 {
        Ground::Light
    } else {
        Ground::Dark
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_form_of_the_answer_and_guesses_nothing() {
        for (answer, is) in [
            (
                "\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?62;22c",
                Some(Ground::Light),
            ),
            ("\x1b]11;rgb:1e/1e/2e\x1b\\", Some(Ground::Dark)),
            ("\x1b]11;rgba:f/f/e/f\x1b\\", Some(Ground::Light)),
            ("\x1b[?1;2c", None),
            ("\x1b]11;rgb:zz/00/00\x07", None),
            ("\x1b]11;rgb:fffff0000/0/0\x07", None),
            ("", None),
        ] {
            assert_eq!(ground(answer), is, "{answer:?}");
        }
        assert!(is_whole(b"\x1b]11;rgb:0c/0c/0c\x07\x1b[?1;2c"));
        assert!(!is_whole(b"\x1b]11;rgb:0c/0c/0c\x07"));
    }
}
