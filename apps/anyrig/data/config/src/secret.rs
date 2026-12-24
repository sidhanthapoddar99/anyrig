//! Notices a login in the config, by its key's name or by its look.

/// Parts of a key's name that only a login has.
const NAMES: [&str; 9] = [
    "secret",
    "password",
    "passwd",
    "passphrase",
    "token",
    "api_key",
    "apikey",
    "private_key",
    "access_key",
];
/// How the well-known kinds of key begin.
const STARTS: [&str; 10] = [
    "-----BEGIN",
    "AKIA",
    "ASIA",
    "AIza",
    "ghp_",
    "github_pat_",
    "glpat-",
    "sk-",
    "xox",
    "eyJ",
];
/// A name or an ID a person types is shorter, or has no mix of cases and digits.
const RANDOM_LENGTH: usize = 32;

/// Says what gives the value away. The value itself is never part of the answer.
pub(crate) fn found(key: &str, text: Option<&str>) -> Option<&'static str> {
    let name = key
        .rsplit('.')
        .next()
        .unwrap_or(key)
        .to_ascii_lowercase()
        .replace('-', "_");
    if NAMES.iter().any(|part| name.contains(part)) {
        return Some("is named like a login");
    }
    let text = text?.trim();
    (STARTS.iter().any(|start| text.starts_with(start)) || looks_random(text))
        .then_some("looks like a key or a token")
}

fn looks_random(text: &str) -> bool {
    let has = |test: fn(&u8) -> bool| text.bytes().any(|b| test(&b));
    text.len() >= RANDOM_LENGTH
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=_".contains(&b))
        && has(u8::is_ascii_lowercase)
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_digit)
}
