//! Files of a session: up in parts through Jupyter's contents API, down as raw bytes with a range.

use std::ops::Range;

use anyrig_provider_contract::{Failure, FailureKind, link::Part};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde_json::{Value, json};

use super::{
    ranges::{is_past_end, part_of, whole},
    session::{Ask, Session, unexpected},
};

/// The largest piece in one request, up or down. Google asks for less than 50 MB, and an answer of more than
/// 32 MiB is not taken in at all.
const MOST: u64 = 16 << 20;

/// The path as Jupyter takes it: from the root of the machine, without the first slash, with every letter
/// encoded that has a meaning in an address.
fn encoded(path: &str) -> Result<String, Failure> {
    let no = |why: &str| {
        let why = format!("Colab takes no path that {why}, so nothing was sent");
        Err(Failure::new(FailureKind::Unsupported, why))
    };
    let Some(inner) = path.strip_prefix('/') else {
        return no("does not begin at the root of the machine");
    };
    let mut all = String::new();
    for name in inner.split('/') {
        if matches!(name, "" | "." | "..") {
            return no("holds an empty name, \".\" or \"..\"");
        }
        if name.chars().any(char::is_control) {
            return no("holds a control character");
        }
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                all.push(char::from(byte));
            } else {
                all.push_str(&format!("%{byte:02X}"));
            }
        }
        all.push('/');
    }
    all.pop();
    Ok(all)
}

fn contents(encoded: &str) -> String {
    format!("/api/contents/{encoded}")
}

/// Sends one part. The file counts only after its last one, and Jupyter keeps what has come until then.
pub(super) async fn put(
    session: &Session,
    path: &str,
    part: Part,
    bytes: &[u8],
) -> Result<(), Failure> {
    if bytes.len() as u64 > MOST {
        let why = "The Colab session takes at most 16 MiB in one part, so nothing was sent";
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    let mut body = json!({
        "type": "file",
        "format": "base64",
        "content": BASE64_STANDARD.encode(bytes),
    });
    let chunk = match part {
        Part::Whole => None,
        Part::First => Some(1),
        Part::Next(number) => Some(i64::from(number)),
        // Alone it adds to the file that is there, so a file of one part goes as a whole one.
        Part::Last => Some(-1),
    };
    if let Some(chunk) = chunk {
        body["chunk"] = json!(chunk);
    }
    let encoded = encoded(path)?;
    let ask = Ask::new("PUT", contents(&encoded)).with_json(&body);
    let answer = session.ask(&ask).await?;
    if answer.is_good() {
        return Ok(());
    }
    // Jupyter makes no folder for a file, and what it says of a missing one is not always the same. The first
    // part begins the file anew, so it may be sent twice. Any later one would stand in it twice.
    let begins = matches!(part, Part::Whole | Part::First);
    let may_lack_folder = matches!(answer.status, 400 | 404 | 409 | 500);
    if begins && may_lack_folder && make_folders(session, &encoded).await? {
        let answer = session.ask(&ask).await?;
        if answer.is_good() {
            return Ok(());
        }
        return Err(unexpected("take the file", &answer));
    }
    Err(unexpected("take the file", &answer))
}

/// Makes the folders that this file lies in, one level with each request, and says whether one was missing. It
/// goes up from the file to the first folder that is there, so it asks about none above that.
async fn make_folders(session: &Session, encoded: &str) -> Result<bool, Failure> {
    let mut missing = Vec::new();
    let mut rest = encoded;
    while let Some((folder, _)) = rest.rsplit_once('/') {
        let there = session.ask(&about(folder)).await?;
        if there.is_good() {
            break;
        }
        if there.status != 404 {
            return Err(unexpected("say what is in a folder", &there));
        }
        missing.push(folder);
        rest = folder;
    }
    for folder in missing.iter().rev() {
        let ask = Ask::new("PUT", contents(folder)).with_json(&json!({ "type": "directory" }));
        let answer = session.ask(&ask).await?;
        if !answer.is_good() {
            return Err(unexpected("make a folder", &answer));
        }
    }
    Ok(!missing.is_empty())
}

/// The facts of a file or a folder, without what is in it.
fn about(encoded: &str) -> Ask {
    Ask::new("GET", format!("{}?content=0", contents(encoded)))
}

pub(super) async fn size(session: &Session, path: &str) -> Result<Option<u64>, Failure> {
    let answer = session.ask(&about(&encoded(path)?)).await?;
    if answer.status == 404 {
        return Ok(None);
    }
    if !answer.is_good() {
        return Err(unexpected("say how large the file is", &answer));
    }
    let said: Value = answer.json().unwrap_or_default();
    if said["type"] == "directory" {
        let why = "The Colab session has a folder where a file was asked for";
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    let size = said["size"].as_u64();
    let size = size.ok_or_else(|| unclear("did not say how large the file is"))?;
    Ok(Some(size))
}

pub(super) async fn read(
    session: &Session,
    path: &str,
    range: Range<u64>,
) -> Result<Vec<u8>, Failure> {
    if range.is_empty() {
        return Ok(Vec::new());
    }
    if range.end - range.start > MOST {
        let why = "anyrig reads at most 16 MiB of a file on Colab at once, so nothing was asked";
        return Err(Failure::new(FailureKind::Unsupported, why));
    }
    let mut ask = Ask::new("GET", format!("/files/{}", encoded(path)?));
    let span = format!("bytes={}-{}", range.start, range.end - 1);
    ask.headers.push(("Range", span));
    // A packed answer would have another length than the range.
    ask.headers.push(("Accept-Encoding", "identity".to_owned()));
    let answer = session.ask(&ask).await?;
    match answer.status {
        206 => part_of(answer, &range),
        416 if is_past_end(&answer, range.start) => Ok(Vec::new()),
        404 => {
            let why = "The Colab session has no such file";
            Err(Failure::new(FailureKind::NoAnswer, why)
                .with_fix("Look for the file on the session, then try again"))
        }
        200 => whole(answer, &range),
        _ => Err(unexpected("send the file", &answer)),
    }
}

pub(super) async fn remove(session: &Session, path: &str) -> Result<(), Failure> {
    let ask = Ask::new("DELETE", contents(&encoded(path)?));
    let answer = session.ask(&ask).await?;
    if answer.is_good() || answer.status == 404 {
        Ok(())
    } else {
        Err(unexpected("remove the file", &answer))
    }
}

pub(super) fn unclear(why: &str) -> Failure {
    Failure::new(FailureKind::NoAnswer, format!("The Colab session {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_keeps_its_meaning() {
        let path = encoded("/content/a b/50%#?.txt").unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(path, "content/a%20b/50%25%23%3F.txt");
        for path in ["content/a", "/", "/a/../b", "/a//b", "/a/", "/a\0"] {
            assert!(encoded(path).is_err(), "{path:?}");
        }
    }
}
