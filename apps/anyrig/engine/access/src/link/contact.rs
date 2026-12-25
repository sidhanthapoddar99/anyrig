//! What a machine says about itself when a link to it opens: whose it is, and how its end stands.

use std::{sync::Arc, time::Duration};

use anyrig_provider_contract::{
    Inside,
    link::{FOLDER, Link, Mark},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use serde::Deserialize;

use super::{
    ANSWER,
    call::{ask, code, strange},
};

const LOOK: &str = include_str!("look.py");
/// The program that ends the machine.
pub(super) const END: &str = include_str!("end.py");

/// What one look does beside looking.
#[derive(Clone, Copy, Default)]
pub(super) struct Also<'a> {
    /// Writes whose the machine is. Never over the mark of another record.
    pub(super) mark: Option<&'a Mark>,
    pub(super) end: Option<Timestamp>,
    /// Starts the program that ends the machine when it does not run.
    pub(super) starts: bool,
    /// Tries whether an end from inside would work.
    pub(super) tests: bool,
    /// How long the program may take until it says that it goes by the end in the file.
    pub(super) wait: Duration,
}

/// Whose a machine is, by the mark on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    Ours(Mark),
    /// It names another record, or it is no mark of anyrig.
    Anothers,
    /// There is no mark.
    Nobodys,
}

#[derive(Debug)]
pub(super) struct Contact {
    /// Where anyrig keeps its files there.
    pub(super) folder: String,
    pub(super) whose: Whose,
    pub(super) clock: Timestamp,
    /// The second in the file, and the one that the program says it goes by.
    pub(super) end: Option<i64>,
    pub(super) seen: Option<i64>,
    /// Whether exactly the program that anyrig sends runs there, and nothing else that calls itself so.
    pub(super) runs: Result<(), String>,
    /// Nothing when nobody asked for the program to be there.
    pub(super) was_running: Option<bool>,
    pub(super) test: Option<i32>,
}

#[derive(Deserialize)]
struct Said {
    folder: String,
    server: Option<String>,
    end: Option<String>,
    #[serde(rename = "end.seen")]
    seen: Option<String>,
    clock: i64,
    programs: Vec<Program>,
    was_running: Option<bool>,
    test: Option<i32>,
}

#[derive(Deserialize)]
struct Program {
    state: String,
    words: Vec<String>,
}

/// Asks the machine. Without a folder it finds that one out too.
pub(super) async fn look(
    link: &Arc<dyn Link>,
    (server, inside): (&RecordId, Inside),
    folder: Option<&str>,
    also: Also<'_>,
) -> Result<Contact, Refusal> {
    let mark = also.mark.map(serde_json::to_string).transpose();
    let mark = mark.map_err(|e| Refusal::internal(format!("A mark is no JSON: {e}")))?;
    let words = (
        folder,
        server,
        mark,
        also.end.map(Timestamp::as_second),
        also.starts.then_some([END, inside.end]),
        also.tests.then_some(inside.test),
        also.wait.as_secs(),
    );
    let code = code(LOOK, "look", &words)?;
    let said = ask(link, server, &code, ANSWER + also.wait).await?;
    read(&said, server, inside).map_err(|why| strange(server, why))
}

/// Reads the answer. It is hostile until every part of it was checked.
fn read(said: &[u8], server: &RecordId, inside: Inside) -> Result<Contact, &'static str> {
    // Something else may print a line of its own while the code starts.
    let line = said.trim_ascii().rsplit(|byte| *byte == b'\n').next();
    let said: Said = serde_json::from_slice(line.unwrap_or_default())
        .map_err(|_| "it is not what the code prints")?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "/._-".contains(c);
    let is_whole = said.folder.starts_with('/')
        && said.folder.ends_with(&format!("/{FOLDER}"))
        && said.folder.chars().all(is_plain)
        && !said.folder.split('/').any(|part| part == "..");
    if !is_whole {
        return Err("its folder has no plain name");
    }
    let bytes = |text: &str| STANDARD.decode(text).map_err(|_| "a file of it is no text");
    let whose = match &said.server {
        None => Whose::Nobodys,
        Some(text) => match serde_json::from_slice::<Mark>(&bytes(text)?) {
            Ok(mark) if mark.server == *server => Whose::Ours(mark),
            _ => Whose::Anothers,
        },
    };
    let second = |text: &Option<String>| -> Result<Option<i64>, &'static str> {
        let Some(text) = text else { return Ok(None) };
        let text = String::from_utf8(bytes(text)?).map_err(|_| "a file of it is no text")?;
        let mut words = text.split_ascii_whitespace();
        let is_its = words.next() == Some(server.as_str());
        Ok(words
            .next()
            .filter(|_| is_its)
            .and_then(|word| word.parse().ok()))
    };
    let runs = runs(&said, server, inside);
    Ok(Contact {
        end: second(&said.end)?,
        seen: second(&said.seen)?,
        clock: Timestamp::from_second(said.clock).map_err(|_| "its clock has no such time")?,
        whose,
        runs,
        was_running: said.was_running,
        test: said.test,
        folder: said.folder,
    })
}

/// Whether what runs there is the program that anyrig sends, word for word, with the end that the provider named.
fn runs(said: &Said, server: &RecordId, inside: Inside) -> Result<(), String> {
    let words = [END, "anyrig-end", server.as_str(), &said.folder, inside.end];
    let words = words.map(|word| STANDARD.encode(word));
    if said.programs.is_empty() {
        return Err("the program that ends it does not run".to_owned());
    }
    for one in &said.programs {
        if one.words != words {
            return Err("another program runs in the place of the one that ends it".to_owned());
        }
        // A stopped one and a dead one end nothing.
        if !["R", "S", "D", "I"].contains(&one.state.as_str()) {
            return Err("the program that ends it stands still".to_owned());
        }
    }
    Ok(())
}

impl Whose {
    /// Refuses unless the mark has this record's ID.
    pub(super) fn check(&self, server: &RecordId) -> Result<(), Refusal> {
        let why = match self {
            Self::Ours(_) => return Ok(()),
            Self::Anothers => "the mark on it names another server",
            Self::Nobodys => "the mark that its start wrote on it is gone",
        };
        Err(Refusal::new(
            Cause::NotOurs,
            format!(
                "anyrig cannot tell that it reaches server {server}: {why}. Nothing was sent to it"
            ),
            format!(
                "Look at it in the provider's own console. If it is yours, end it: anyrig down {server}"
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSIDE: Inside = Inside {
        test: "true",
        end: "leave",
    };

    fn said(server: &RecordId, marked: &RecordId, state: &str, end: &str) -> Vec<u8> {
        let mark = Mark {
            server: marked.clone(),
            project: None,
            asked_at: Timestamp::UNIX_EPOCH,
            planned_end: Timestamp::UNIX_EPOCH,
            pending: true,
        };
        let text = |text: &str| STANDARD.encode(text);
        let folder = "/work/.anyrig";
        let words = [END, "anyrig-end", server.as_str(), folder, end].map(text);
        let file = text(&format!("{server} 1767240000\n"));
        let all = serde_json::json!({
            "folder": folder,
            "server": text(&serde_json::to_string(&mark).expect("JSON")),
            "end": file,
            "end.seen": file,
            "clock": 1_767_225_600,
            "programs": [{ "pid": 7, "state": state, "words": words }],
            "was_running": true,
            "test": 0,
        });
        format!("a line of its own\n{all}\n").into_bytes()
    }

    #[test]
    fn a_mark_of_another_record_is_never_ours() {
        let [ours, other] = [1, 2].map(|at| RecordId::from_parts(at, [1; 10]));
        let contact = read(&said(&ours, &ours, "S", "leave"), &ours, INSIDE).expect("read");
        assert!(contact.whose.check(&ours).is_ok() && contact.runs.is_ok());
        assert_eq!(
            (contact.end, contact.seen),
            (Some(1_767_240_000), Some(1_767_240_000))
        );
        let contact = read(&said(&ours, &other, "S", "leave"), &ours, INSIDE).expect("read");
        let refusal = contact.whose.check(&ours).expect_err("another's");
        assert_eq!(refusal.cause, Cause::NotOurs);
    }

    /// Only the program that was sent, awake and with the provider's own end, counts as an end.
    #[test]
    fn a_program_that_stands_still_or_does_something_else_is_no_end() {
        let ours = RecordId::from_parts(1, [1; 10]);
        for (state, end) in [("T", "leave"), ("Z", "leave"), ("S", "true")] {
            let contact = read(&said(&ours, &ours, state, end), &ours, INSIDE).expect("read");
            assert!(contact.runs.is_err(), "{state} {end}");
        }
    }
}
