//! One call: code that goes to the machine with its words, and what it prints.

use std::{sync::Arc, time::Duration};

use anyrig_provider_contract::{
    Failure, FailureKind,
    link::{Link, Outcome},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::clean,
};
use serde::Serialize;
use tokio::time::timeout;

use super::BOTH;

/// The most that the answer to one question may hold.
const MOST: usize = 4 * 1024 * 1024;
/// How much of an error's text is shown.
const SHOWN: usize = 300;

/// The code with a call of one of its functions. The words go as numbers, so none of them can become code.
pub(super) fn code(text: &str, function: &str, words: &impl Serialize) -> Result<String, Refusal> {
    let words = serde_json::to_vec(words)
        .map_err(|e| Refusal::internal(format!("The words of a call are no JSON: {e}")))?;
    let words: String = words.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{BOTH}\n{text}\n\n{function}(*json.loads(bytes.fromhex(\"{words}\")))\n"
    ))
}

/// Runs the code to its end and gives what it printed.
pub(super) async fn ask(
    link: &Arc<dyn Link>,
    server: &RecordId,
    code: &str,
    most: Duration,
) -> Result<Vec<u8>, Refusal> {
    let (mut said, mut is_too_much) = (Vec::new(), false);
    let mut keep = |piece: &[u8]| {
        is_too_much |= said.len() + piece.len() > MOST;
        if !is_too_much {
            said.extend_from_slice(piece);
        }
    };
    let Ok(outcome) = timeout(most, link.code(code, &mut keep)).await else {
        // It may be stuck there, and nobody waits for it any more.
        let _ = timeout(Duration::from_secs(5), link.interrupt()).await;
        let seconds = most.as_secs();
        let why = format!("nothing came within {seconds} seconds");
        return Err(no_answer(server, &why));
    };
    match outcome.map_err(|failure| refused(server, failure))? {
        Outcome::Done if is_too_much => Err(strange(server, "it is much too long")),
        Outcome::Done => Ok(said),
        other => Err(no_answer(server, &told(&other))),
    }
}

/// Why code did not come to its end, in words that no machine can bend.
pub(super) fn told(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Done => "its answer ended too early".to_owned(),
        Outcome::Raised { name, text } => {
            let text: String = text.trim().chars().take(SHOWN).collect();
            format!("its Python stopped with {}: {}", clean(name), clean(&text))
        }
        Outcome::Died => "its Python died".to_owned(),
    }
}

/// The refusal for a link that did not carry something. A missing login or a missing right stays what it is.
pub(super) fn refused(server: &RecordId, failure: Failure) -> Refusal {
    match failure.kind {
        FailureKind::NoAnswer | FailureKind::Unreachable | FailureKind::RateLimited => {
            let refusal = no_answer(server, &clean(&failure.message));
            // The provider may know better than anybody else, such as that the machine is not there any more.
            match failure.fix {
                Some(fix) => Refusal { fix, ..refusal },
                None => refusal,
            }
        }
        _ => failure.into(),
    }
}

pub(crate) fn no_answer(server: &RecordId, why: &str) -> Refusal {
    Refusal::new(
        Cause::NoConnection,
        format!(
            "Server {server} gives no answer: {}",
            why.trim_end_matches('.')
        ),
        "Look at this computer's network, then try again",
    )
}

/// The refusal for an answer that no code of anyrig gives.
pub(super) fn strange(server: &RecordId, why: &str) -> Refusal {
    Refusal::new(
        Cause::CannotTell,
        format!("The answer of server {server} makes no sense: {why}"),
        format!("Try again. If it stays, end the server: anyrig down {server}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command may hold anything, and none of it may become a part of the code around it.
    #[test]
    fn no_word_becomes_code() {
        let words = ("\"))\nimport os\n", vec!["$(touch x)", "\u{0}'"]);
        let code = code("import json", "f", &words).expect("a call");
        let line = code.lines().last().expect("a line");
        let inside = line
            .strip_prefix("f(*json.loads(bytes.fromhex(\"")
            .and_then(|rest| rest.strip_suffix("\")))"))
            .expect("nothing but numbers between");
        assert!(inside.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}
