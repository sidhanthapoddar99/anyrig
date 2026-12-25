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
const BEFORE: [&str; 11] = [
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
];
/// The words that a name follows. After the first ones every word is a name that is none of [`ORDINARY`]. After the
/// others one is when it looks like a name.
const ALWAYS: [&str; 5] = [
    "project",
    "subscription",
    "tenant",
    "directory",
    "--subscription",
];
const SOMETIMES: [&str; 4] = ["account", "user", "team", "organization"];
const ORDINARY: [&str; 28] = [
    "a", "an", "and", "anyrig", "are", "at", "before", "budget", "by", "can", "cannot", "file",
    "for", "has", "holds", "in", "is", "it", "may", "must", "names", "of", "on", "or", "that",
    "to", "was", "with",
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
    let parts = after_a_word(word);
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
        ] {
            assert_eq!(nameless(text), shown);
        }
        for same in [
            "AWS refused ec2:RunInstances: InsufficientInstanceCapacity: no c7a.8xlarge in eu-central-1a",
            "The project is not ready, and the user may ask again in 30 seconds",
            "Vast.ai refused a list with 429: API requests too frequent",
        ] {
            assert_eq!(nameless(same), same);
        }
    }
}
