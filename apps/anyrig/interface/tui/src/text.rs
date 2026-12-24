//! Text that has to fit: how wide it is on the screen, cutting, filling and wrapping it.

use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

const CUT: &str = "…";

/// A name or a command as it may stand on one line. A control character in it could change the terminal
/// or the width, so each one becomes a space.
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub(crate) fn width(text: &str) -> usize {
    text.width()
}

/// The longest start of `text` that fits, by whole characters.
fn start(text: &str, room: usize) -> &str {
    let mut end = 0;
    for (at, c) in text.char_indices() {
        let next = at + c.len_utf8();
        if text[..next].width() > room {
            break;
        }
        end = next;
    }
    &text[..end]
}

/// The text, cut with a sign when it is too wide.
pub(crate) fn clip(text: &str, room: usize) -> String {
    if text.width() <= room {
        return text.to_owned();
    }
    if room == 0 {
        return String::new();
    }
    format!("{}{CUT}", start(text, room - 1).trim_end())
}

/// The longest end of the text that fits, for what is being typed.
pub(crate) fn tail(text: &str, room: usize) -> String {
    let mut from = 0;
    while text[from..].width() > room {
        from += text[from..].chars().next().map_or(1, char::len_utf8);
    }
    text[from..].to_owned()
}

/// Breaks at spaces, and inside a word only when the word alone is too wide. Never empty.
pub(crate) fn wrap(text: &str, room: usize) -> Vec<String> {
    let room = room.max(1);
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let before = lines.len();
        let mut line = String::new();
        for word in clean(part).split_whitespace() {
            let gap = usize::from(!line.is_empty());
            if line.width() + gap + word.width() <= room {
                if gap == 1 {
                    line.push(' ');
                }
                line.push_str(word);
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut left = word;
            while left.width() > room {
                let head = start(left, room);
                // A path breaks behind one of its parts, unless that leaves the line half empty.
                let head = match head.rfind('/') {
                    Some(at) if head[..=at].width() * 2 > room => &head[..=at],
                    _ => head,
                };
                // A character wider than the whole room still has to go somewhere.
                let head = if head.is_empty() {
                    &left[..left.chars().next().map_or(left.len(), char::len_utf8)]
                } else {
                    head
                };
                lines.push(head.to_owned());
                left = &left[head.len()..];
            }
            line.push_str(left);
        }
        if !line.is_empty() || lines.len() == before {
            lines.push(line);
        }
    }
    lines
}

/// The parts of a line, each with the line's own style under its own. A line that becomes a part of another
/// one would lose that style.
pub(crate) fn spans(line: Line<'static>) -> Vec<Span<'static>> {
    let under = line.style;
    let parts = line.spans.into_iter();
    parts
        .map(|span| Span::styled(span.content, under.patch(span.style)))
        .collect()
}

/// Exactly `room` wide: cut with a sign, or filled with spaces.
pub(crate) fn fit(line: Line<'static>, room: usize) -> Line<'static> {
    let wide = line.width();
    let mut spans = spans(line);
    if wide > room {
        spans = cut(spans, room);
    }
    let wide: usize = spans.iter().map(Span::width).sum();
    if wide < room {
        spans.push(Span::raw(" ".repeat(room - wide)));
    }
    Line::from(spans)
}

fn cut(spans: Vec<Span<'static>>, room: usize) -> Vec<Span<'static>> {
    if room == 0 {
        return Vec::new();
    }
    let (mut left, mut out) = (room - 1, Vec::new());
    for span in spans {
        let wide = span.width();
        if wide > left {
            let head = start(&span.content, left).to_owned();
            out.push(Span::styled(format!("{head}{CUT}"), span.style));
            return out;
        }
        left -= wide;
        out.push(span);
    }
    out
}

/// One at each end of the room. The left one is cut first, because the right one is the short one.
pub(crate) fn ends(left: Line<'static>, right: Line<'static>, room: usize) -> Line<'static> {
    let wide = right.width();
    if wide == 0 {
        return fit(left, room);
    }
    if wide >= room {
        return fit(right, room);
    }
    let mut line = fit(left, room - wide - 1);
    line.spans.push(Span::raw(" "));
    line.spans.extend(spans(right));
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_breaks_between_its_parts() {
        let lines = wrap("/home/sample/.anyrig/config.toml", 24);
        assert_eq!(lines, ["/home/sample/.anyrig/", "config.toml"]);
        assert_eq!(wrap("/a/bbbbbbbbbbbb", 10), ["/a/bbbbbbb", "bbbbb"]);
    }

    #[test]
    fn cuts_by_width_and_not_by_letters() {
        assert_eq!(clip("loom-bench", 10), "loom-bench");
        assert_eq!(clip("loom-bench", 6), "loom-…");
        assert_eq!(clip("東京東京", 5), "東京…");
        assert_eq!(clip("abc", 0), "");
        assert_eq!(fit(Line::from("東京東京"), 4).width(), 4);
    }

    #[test]
    fn wraps_at_spaces_and_breaks_only_a_word_that_is_too_long() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
        assert_eq!(wrap("", 3), [""]);
        assert_eq!(wrap("a\nb", 9), ["a", "b"]);
        assert_eq!(wrap("東", 1), ["東"]);
    }

    #[test]
    fn keeps_what_stands_at_the_right_end() {
        let line = ends(Line::from("a long name"), Line::from("$5"), 10);
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "a long… $5");
    }

    #[test]
    fn a_control_character_never_reaches_the_terminal() {
        assert_eq!(clean("a\u{1b}[31mb\tc"), "a [31mb c");
    }
}
