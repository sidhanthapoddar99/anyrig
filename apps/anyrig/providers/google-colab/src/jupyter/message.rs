//! The messages of a kernel, in the form that the Jupyter server gives them on a WebSocket: one text of JSON for
//! each, on a channel that stands in it.

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

/// How much of an error's own words is kept.
const ERROR: usize = 2000;

/// The request that runs `code`, once, without a place in the kernel's history and without a way to ask a person.
/// With `ends_queue` an error in it stops what waits behind it.
pub(super) fn execute(
    id: &str,
    session: &str,
    now: Timestamp,
    code: &str,
    ends_queue: bool,
) -> String {
    json!({
        "header": {
            "msg_id": id,
            "msg_type": "execute_request",
            "username": "anyrig",
            "session": session,
            "date": now.to_string(),
            "version": "5.3",
        },
        "parent_header": {},
        "metadata": {},
        "content": {
            "code": code,
            "silent": false,
            "store_history": false,
            "user_expressions": {},
            "allow_stdin": false,
            "stop_on_error": ends_queue,
        },
        "buffers": [],
        "channel": "shell",
    })
    .to_string()
}

/// An error that the code raised, in words that a terminal can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Raised {
    pub(super) name: String,
    pub(super) text: String,
}

/// What one message says about our request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum News {
    /// The kernel took the code and runs it from now on.
    Begun,
    Printed(String),
    Raised(Raised),
    /// Everything that the code printed has come.
    Idle,
    /// How the code ended, with the error when it raised one.
    Replied(Option<Raised>),
    /// The interpreter ended and with it the code.
    Died,
    /// Nothing about our request.
    Other,
}

#[derive(Deserialize)]
struct Message {
    channel: Option<String>,
    header: Header,
    parent_header: Option<Parent>,
    #[serde(default)]
    content: Value,
}

#[derive(Deserialize)]
struct Header {
    msg_type: String,
}

/// Empty for what the server says by itself.
#[derive(Default, Deserialize)]
struct Parent {
    #[serde(default)]
    msg_id: String,
}

/// Reads one message. An answer to another request says nothing here, and one that cannot be read is an error,
/// because output may have stood in it.
pub(super) fn read(text: &str, id: &str) -> Result<News, &'static str> {
    let message: Message =
        serde_json::from_str(text).map_err(|_| "it sent a message that is none of Jupyter's")?;
    let content = &message.content;
    let word = |name: &str| content[name].as_str();
    let kind = message.header.msg_type.as_str();
    // The server says this by itself, so it belongs to no request. The kernel is ours alone.
    let is_dead = matches!(word("execution_state"), Some("restarting" | "dead"));
    if kind == "status" && is_dead {
        return Ok(News::Died);
    }
    let parent = message.parent_header.unwrap_or_default();
    if parent.msg_id != id {
        return Ok(News::Other);
    }
    match (message.channel.as_deref().unwrap_or_default(), kind) {
        ("iopub", "execute_input") => Ok(News::Begun),
        // The server holds a kernel back that prints too fast, and says so in this place. The output has a hole.
        ("iopub", "stream") if word("text").is_some_and(is_hole) => {
            Err("it threw a part of the output away, because it came too fast")
        }
        // What goes to stderr are Python's own warnings. In the middle of a line of the output they would make
        // it unreadable, and an error that nobody caught comes as a message of its own.
        ("iopub", "stream") if word("name") == Some("stderr") => Ok(News::Other),
        ("iopub", "stream") => {
            let text = word("text").ok_or("it sent output without a text")?;
            Ok(News::Printed(text.to_owned()))
        }
        ("iopub", "error") => Ok(News::Raised(raised(content))),
        ("iopub", "status") if word("execution_state") == Some("idle") => Ok(News::Idle),
        ("shell", "execute_reply") => match word("status") {
            Some("ok") => Ok(News::Replied(None)),
            Some("error") => Ok(News::Replied(Some(raised(content)))),
            Some("aborted" | "abort") => Err("it turned the code away"),
            _ => Err("it did not say how the code ended"),
        },
        _ => Ok(News::Other),
    }
}

/// The words of the Jupyter server when it drops output, for too many bytes or for too many messages.
fn is_hole(text: &str) -> bool {
    ["IOPub data rate exceeded", "IOPub message rate exceeded"]
        .iter()
        .any(|words| text.trim_start().starts_with(words))
}

fn raised(content: &Value) -> Raised {
    let word = |name: &str| plain(content[name].as_str().unwrap_or_default(), ERROR);
    let name = word("ename");
    let is_named = !name.is_empty();
    Raised {
        name: if is_named { name } else { "Error".to_owned() },
        text: word("evalue"),
    }
}

/// A foreign text on one line, without anything that a terminal would act on, and cut at `most` letters.
pub(super) fn plain(text: &str, most: usize) -> String {
    let mut all = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' => match letters.next() {
                // A colour or a move of the cursor ends with the first letter in this range.
                Some('[') => while letters.next().is_some_and(|l| !('@'..='~').contains(&l)) {},
                // A title or a link ends with a bell, or with ESC and a backslash. The backslash stays, which
                // does no harm.
                Some(']') => {
                    while letters
                        .next_if(|l| !matches!(l, '\u{7}' | '\u{1b}'))
                        .is_some()
                    {}
                }
                _ => {}
            },
            // These turn the direction of the text, so that it reads as another one.
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            letter if letter.is_control() || letter.is_whitespace() => {
                if !all.ends_with(' ') {
                    all.push(' ');
                }
            }
            letter => all.push(letter),
        }
    }
    let all = all.trim();
    match all.char_indices().nth(most) {
        Some((end, _)) => format!("{} …", &all[..end]),
        None => all.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(
        channel: &str,
        kind: &str,
        parent: &Value,
        content: &Value,
    ) -> Result<News, &'static str> {
        let message = json!({
            "channel": channel,
            "header": { "msg_type": kind },
            "parent_header": parent,
            "content": content,
        });
        read(&message.to_string(), "ours")
    }

    #[test]
    fn only_answers_to_our_request_count() {
        let ours = json!({ "msg_id": "ours" });
        let idle = json!({ "execution_state": "idle" });
        assert_eq!(said("iopub", "status", &ours, &idle), Ok(News::Idle));
        for parent in [json!({ "msg_id": "theirs" }), json!({}), Value::Null] {
            assert_eq!(said("iopub", "status", &parent, &idle), Ok(News::Other));
        }
        // The server tells of a dead interpreter by itself.
        let dead = json!({ "execution_state": "restarting" });
        assert_eq!(said("iopub", "status", &json!({}), &dead), Ok(News::Died));
        assert!(read("<html>", "ours").is_err());
    }

    #[test]
    fn output_with_a_hole_is_no_output() {
        let ours = json!({ "msg_id": "ours" });
        let warning = json!({ "name": "stderr", "text": "a warning" });
        assert_eq!(said("iopub", "stream", &ours, &warning), Ok(News::Other));
        let hole =
            json!({ "name": "stderr", "text": "IOPub data rate exceeded.\nThe Jupyter server" });
        assert!(said("iopub", "stream", &ours, &hole).is_err());
        assert!(said("iopub", "stream", &ours, &json!({ "name": "stdout" })).is_err());
    }

    #[test]
    fn a_foreign_text_cannot_act_on_a_terminal() {
        assert_eq!(plain("\u{1b}[0;31mred\u{1b}[0m\r\n  text", 100), "red text");
        assert_eq!(plain("\u{1b}]0;title\u{7}text", 100), "text");
        assert_eq!(plain("a\u{202e}b\u{0}c", 100), "ab c");
        assert_eq!(plain("é€𝄞x", 3), "é€𝄞 …");
        assert_eq!(plain("\u{1b}[", 3), "");
    }
}
