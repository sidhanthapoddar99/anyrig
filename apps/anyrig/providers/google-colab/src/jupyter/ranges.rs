//! Whether an answer holds exactly the bytes of a file that were asked for.

use std::ops::Range;

use anyrig_http::Answer;
use anyrig_provider_contract::Failure;

use super::files::unclear;

/// The file as a whole. Jupyter answers so when the range covers all of it. A longer one means that it did not heed
/// the range, and a length that it does not name could be that of an answer that broke off.
pub(super) fn whole(answer: Answer, range: &Range<u64>) -> Result<Vec<u8>, Failure> {
    let is_plain = answer
        .header("content-encoding")
        .is_none_or(|how| how == "identity");
    // With the second header the end of the answer is marked in it, and one without that end never comes here.
    let is_complete =
        answer.header("content-length").is_some() || answer.header("transfer-encoding").is_some();
    if range.start == 0 && is_plain && is_complete && answer.body.len() as u64 <= range.end {
        Ok(answer.body)
    } else {
        Err(unclear(
            "sent another part of the file than the one asked for",
        ))
    }
}

/// The bytes, when they are exactly those of `range`, or those up to the end of the file.
pub(super) fn part_of(answer: Answer, range: &Range<u64>) -> Result<Vec<u8>, Failure> {
    if answer
        .header("content-encoding")
        .is_some_and(|how| how != "identity")
    {
        return Err(unclear(
            "packed a part of the file, so its length says nothing",
        ));
    }
    let span = answer.header("content-range").and_then(span);
    let Some((first, last, total)) = span else {
        return Err(unclear("did not say which part of the file it sent"));
    };
    // `last` is the place of the last byte itself, and the end of the file may come before the range's.
    let end = total.map_or(range.end, |total| total.min(range.end));
    let is_ours = first == range.start && last.checked_add(1) == Some(end);
    let is_whole = answer.body.len() as u64 == end.saturating_sub(range.start);
    if is_ours && is_whole {
        Ok(answer.body)
    } else {
        Err(unclear(
            "sent another part of the file than the one asked for",
        ))
    }
}

/// `bytes 0-99/1234`, or `bytes 0-99/*` when the length is not known.
fn span(text: &str) -> Option<(u64, u64, Option<u64>)> {
    let (places, total) = text.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = places.split_once('-')?;
    let total = match total {
        "*" => None,
        total => Some(total.parse().ok()?),
    };
    Some((first.parse().ok()?, last.parse().ok()?, total))
}

/// Whether a refused range began behind the end, as `bytes */1234` says.
pub(super) fn is_past_end(answer: &Answer, start: u64) -> bool {
    let said = answer.header("content-range");
    let total = said.and_then(|said| said.strip_prefix("bytes */")?.parse::<u64>().ok());
    total.is_some_and(|total| total <= start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(range: &str, bytes: usize) -> Answer {
        Answer {
            status: 206,
            date: None,
            headers: vec![("content-range".to_owned(), range.to_owned())],
            body: vec![0; bytes],
        }
    }

    #[test]
    fn a_whole_file_is_taken_only_when_all_of_it_was_asked_for() {
        let is_taken = |range: Range<u64>, bytes: usize, header: &str| {
            let answer = Answer {
                status: 200,
                headers: vec![(header.to_owned(), bytes.to_string())],
                ..answer("", bytes)
            };
            whole(answer, &range).is_ok()
        };
        assert!(is_taken(0..10, 10, "content-length"));
        assert!(is_taken(0..10, 4, "content-length"));
        assert!(!is_taken(0..10, 11, "content-length"));
        assert!(!is_taken(5..10, 5, "content-length"));
        assert!(!is_taken(0..10, 4, "date"));
        assert!(!is_taken(0..10, 4, "content-encoding"));
    }

    #[test]
    fn a_part_is_the_one_that_was_asked_for() {
        let is_taken = |said: &str, bytes: usize| part_of(answer(said, bytes), &(10..20)).is_ok();
        assert!(is_taken("bytes 10-19/100", 10));
        assert!(is_taken("bytes 10-19/*", 10));
        // The file ends inside the range.
        assert!(is_taken("bytes 10-14/15", 5));
        for (said, bytes) in [
            ("bytes 10-19/100", 9),
            ("bytes 10-19/100", 11),
            ("bytes 0-9/100", 10),
            ("bytes 10-14/100", 5),
            ("bytes 10-24/100", 15),
            ("bytes */100", 10),
            ("", 10),
        ] {
            assert!(!is_taken(said, bytes), "{said} with {bytes} bytes");
        }
    }
}
