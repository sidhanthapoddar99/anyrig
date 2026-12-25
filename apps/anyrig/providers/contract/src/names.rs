//! What a provider says when it refuses, without the names of things in the account. A refusal is kept beside a price
//! list and shown on pages, and the number of an account or the address of a person has no business there.
//!
//! It stands here once for every provider, because each new one would otherwise forget another part. It goes by the
//! forms that such names have, and it rather hides a word too many than one too few.

use anyrig_types::cause::Refusal;

const LEFT_OUT: &str = "(left out)";
/// Numbers of accounts and projects are at least this long. Prices, ports and counts are shorter.
const LONG_NUMBER: usize = 9;
/// The words before a name in a path or an option, in small letters.
const BEFORE: [&str; 22] = [
    "projects/",
    "project=",
    "project:",
    "project_id=",
    "project_id:",
    "subscriptions/",
    "subscription=",
    "resourcegroups/",
    "serviceaccounts/",
    "accounts/",
    "users/",
    "buckets/",
    "bucket/",
    "bucket=",
    "/b/",
    "containers/",
    "repositories/",
    "s3://",
    "gs://",
    "storage.googleapis.com/",
    "amazonaws.com/",
    ".core.windows.net/",
];
/// The ends of the addresses in which a name comes first, such as `films.s3.eu-central-1.amazonaws.com`.
const BEHIND: [&str; 7] = [
    ".s3.",
    ".s3-",
    ".dkr.ecr.",
    ".storage.googleapis.com",
    ".blob.core.",
    ".dfs.core.",
    ".azurecr.io",
];
/// The words that a name follows. After the first ones every word is a name that is none of [`ORDINARY`]. After the
/// others one is when it looks like a name.
const ALWAYS: [&str; 6] = [
    "project",
    "subscription",
    "tenant",
    "directory",
    "--subscription",
    "bucket",
];
const SOMETIMES: [&str; 6] = [
    "account",
    "user",
    "team",
    "organization",
    "container",
    "repository",
];
const ORDINARY: [&str; 34] = [
    "a", "an", "and", "anyrig", "are", "at", "before", "budget", "by", "can", "cannot", "file",
    "for", "has", "holds", "in", "is", "it", "may", "must", "names", "of", "on", "or", "that",
    "to", "was", "with", "name", "owner", "policy", "you", "does", "from",
];

/// The same refusal as it may be kept.
pub fn without_names(why: &Refusal) -> Refusal {
    Refusal {
        cause: why.cause,
        message: nameless(&why.message),
        fix: nameless(&why.fix),
    }
}

/// The text on one line, with each name in it left out.
pub fn nameless(text: &str) -> String {
    let mut before = String::new();
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        words.push(one(&before, word));
        before = bare(word).to_ascii_lowercase();
    }
    words.join(" ")
}

/// A word without the signs around it.
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
}

fn one(before: &str, word: &str) -> String {
    let inside = bare(word);
    let has_name = |name: &&str| *name == before;
    let is_ordinary = ORDINARY.contains(&inside.to_ascii_lowercase().as_str());
    let looks_like_one = word.starts_with(['\'', '"', '`', '\u{201c}', '\u{2018}'])
        || inside
            .chars()
            .any(|c| c.is_ascii_digit() || c == '-' || c == '_');
    let is_named = ALWAYS.iter().any(&has_name) && !is_ordinary
        || SOMETIMES.iter().any(has_name) && looks_like_one;
    if !inside.is_empty() && (is_named || is_private(inside)) {
        return word.replacen(inside, LEFT_OUT, 1);
    }
    if let Some((front, _)) = word.split_once("arn:") {
        return format!("{front}{LEFT_OUT}");
    }
    let parts = after_a_word(&before_an_end(word));
    let hide = |part: &str| {
        let inside = bare(part);
        if is_private(inside) {
            part.replacen(inside, LEFT_OUT, 1)
        } else {
            part.to_owned()
        }
    };
    parts.split('/').map(hide).collect::<Vec<_>>().join("/")
}

/// Whether the word itself tells whose it is: an address of a person or of a wallet, an ID, or a long number.
fn is_private(word: &str) -> bool {
    let mail = word.split_once('@');
    let is_mail = mail.is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
    let is_wallet = word.starts_with("akash1") && word.len() > 20;
    let mut numbers = word.split(|c: char| !c.is_ascii_digit());
    let is_long = |part: &str| part.len() >= LONG_NUMBER;
    let is_one = !word.contains('/');
    is_one && (is_mail || is_wallet || has_uuid(word) || numbers.any(is_long))
}

/// Whether an ID such as `9b2e4a70-1c3d-4e5f-8a9b-0c1d2e3f4a5b` stands in it.
fn has_uuid(word: &str) -> bool {
    const LENGTHS: [usize; 5] = [8, 4, 4, 4, 12];
    let parts: Vec<&str> = word.split(|c: char| !c.is_ascii_hexdigit()).collect();
    parts
        .windows(LENGTHS.len())
        .any(|its| its.iter().map(|part| part.len()).eq(LENGTHS))
}

/// Leaves out the name in front of each end in [`BEHIND`], back to the sign before it.
fn before_an_end(word: &str) -> String {
    let small = word.to_ascii_lowercase();
    let found = BEHIND.iter().filter_map(|end| small.find(end)).min();
    let Some(at) = found.filter(|at| word.is_char_boundary(*at)) else {
        return word.to_owned();
    };
    let (front, behind) = word.split_at(at);
    let is_sign = |c: char| !(c.is_alphanumeric() || "-_.".contains(c));
    let begin = front.rfind(is_sign).map_or(0, |sign| {
        sign + front[sign..].chars().next().map_or(0, char::len_utf8)
    });
    if begin == at {
        return word.to_owned();
    }
    format!("{}{LEFT_OUT}{behind}", &front[..begin])
}

/// Leaves out what stands behind each word of [`BEFORE`], up to the next sign that ends a name, and every long number
/// in a path.
fn after_a_word(word: &str) -> String {
    let mut out = String::new();
    let mut rest = word;
    while !rest.is_empty() {
        let small = rest.to_ascii_lowercase();
        let found = BEFORE
            .iter()
            .filter_map(|name| Some((small.find(name)?, name.len())));
        let Some((at, length)) = found.min() else {
            break;
        };
        let (front, behind) = rest.split_at(at + length);
        let end = behind
            .find(|c: char| !(c.is_alphanumeric() || "-_.:%()@".contains(c)))
            .unwrap_or(behind.len());
        // A full stop behind a name ends the sentence.
        let name = behind[..end].trim_end_matches(['.', ':']);
        out += front;
        if !name.is_empty() {
            out += LEFT_OUT;
        }
        rest = &behind[name.len()..];
    }
    out += rest;
    numbers(&out)
}

fn numbers(text: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    // One more sign at the end, so that a number there ends too.
    for c in text.chars().map(Some).chain([None]) {
        if let Some(c) = c.filter(char::is_ascii_digit) {
            digits.push(c);
            continue;
        }
        if digits.len() >= LONG_NUMBER {
            out += LEFT_OUT;
        } else {
            out += &digits;
        }
        digits.clear();
        out.extend(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Failure, FailureKind, Seen, Thing};

    /// The list of all that costs money is kept and shown beside the others, so what a login may not see says no name.
    #[test]
    fn a_list_that_may_not_be_read_names_nobody() {
        let why = "s3:ListBucket was refused for arn:aws:s3:::ada-films and bucket ada-films";
        let why = Failure::new(FailureKind::NotAllowed, why);
        let all = Seen::listed(Thing::Bucket, "buckets", Err(why)).expect("one line");
        assert!(all[0].state.starts_with("not known: s3:ListBucket"));
        assert!(!all[0].state.contains("ada-films"), "{}", all[0].state);
    }

    #[test]
    fn every_form_of_a_name_is_left_out_and_the_rest_stays() {
        for (text, shown) in [
            (
                "User: arn:aws:iam::123456789012:user/ada is not authorized to perform: ec2:RunInstances",
                "User: (left out) is not authorized to perform: ec2:RunInstances",
            ),
            ("Account 123456789012, please", "Account (left out), please"),
            // One without a number still ends in a name.
            (
                "No access to arn:aws:s3:::ada-films today",
                "No access to (left out) today",
            ),
            (
                "API has not been used in project loomworks before or it is off",
                "API has not been used in project (left out) before or it is off",
            ),
            (
                "Permission denied on 'projects/my-proj-1/zones/a' (or it may not exist)",
                "Permission denied on 'projects/(left out)/zones/a' (or it may not exist)",
            ),
            (
                "run: gcloud iam roles create anyrig --project=my-proj. Then again",
                "run: gcloud iam roles create anyrig --project=(left out). Then again",
            ),
            (
                "over scope '/subscriptions/9b2e4a70-1c3d-4e5f-8a9b-0c1d2e3f4a5b/resourceGroups/ada'",
                "over scope '/subscriptions/(left out)/resourceGroups/(left out)'",
            ),
            (
                "The client 'ada@example.com' with object id '9b2e4a70-1c3d-4e5f-8a9b-0c1d2e3f4a5b' may not",
                "The client '(left out)' with object id '(left out)' may not",
            ),
            (
                "akash1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq: insufficient funds",
                "(left out): insufficient funds",
            ),
            (
                "The user 'ada' is unknown",
                "The user '(left out)' is unknown",
            ),
            // A bucket is often called after its owner, and some names have the number of the account in them.
            (
                "The bucket ada-films is not empty, and bucket \"loom\" is not there",
                "The bucket (left out) is not empty, and bucket \"(left out)\" is not there",
            ),
            (
                "PUT https://ada-films.s3.eu-central-1.amazonaws.com/one.bin failed",
                "PUT https://(left out).s3.eu-central-1.amazonaws.com/(left out) failed",
            ),
            (
                "No access to https://adastore.blob.core.windows.net/films",
                "No access to https://(left out).blob.core.windows.net/(left out)",
            ),
            (
                "GET /storage/v1/b/ada-films/o and gs://ada-films/one were refused",
                "GET /storage/v1/b/(left out)/o and gs://(left out)/one were refused",
            ),
            (
                "denied on projects/_/buckets/ada-films/objects/one",
                "denied on projects/(left out)/buckets/(left out)/objects/one",
            ),
        ] {
            assert_eq!(nameless(text), shown);
        }
        for same in [
            "AWS refused ec2:RunInstances: InsufficientInstanceCapacity: no c7a.8xlarge in eu-central-1a",
            "The project is not ready, and the user may ask again in 30 seconds",
            "Vast.ai refused a list with 429: API requests too frequent",
            "The bucket is not there, and the bucket policy says who may look",
        ] {
            assert_eq!(nameless(same), same);
        }
    }
}
