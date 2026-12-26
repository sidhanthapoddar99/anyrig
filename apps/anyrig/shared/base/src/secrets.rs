//! A command as it may be kept and shown: with a mark in the place of each password, key and token.
//!
//! No rule finds every secret, because a program may take one as any word. So these rules take too much rather than too
//! little: a word that was no secret costs nothing, and the command itself runs with every word as it was typed.

use std::{env, sync::LazyLock};

/// What stands in the place of a secret.
pub const MARK: &str = "[secret]";

/// Parts of a name that only a secret has. A name is compared in small letters and without `-`, `_` and `.`.
const PARTS: [&str; 12] = [
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "requirepass",
    "secret",
    "credential",
    "apikey",
    "accesskey",
    "privatekey",
    "authorization",
    "fromliteral",
];
/// How the name of a secret can end.
const ENDS: [&str; 6] = ["token", "pass", "pwd", "key", "cookie", "signature"];
/// What says it only as the last word of a name, because longer words end like that too.
const LAST: [&str; 6] = ["auth", "pat", "pin", "otp", "sig", "pw"];
/// A name that ends so says where a secret is, and does not hold one.
const PLACES: [&str; 4] = ["file", "path", "stdin", "fd"];

/// How well-known keys and tokens begin.
const STARTS: [&str; 24] = [
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "eyJ",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "hf_",
    "sk-",
    "sk_live_",
    "rk_live_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxs-",
    "npm_",
    "pypi-",
    "dckr_pat_",
    "SG.",
];
/// The shortest of those keys is longer.
const KEY_LENGTH: usize = 16;
/// A word of letters and digits that a person types is shorter, or has no mix of cases and digits.
const RANDOM_LENGTH: usize = 32;
/// The value of a variable is looked for in a command only when it is no common word.
const VALUE_LENGTH: usize = 8;

/// The values of this program's own variables that are named like a secret. A shell puts them into a command before
/// anyrig sees it, so `tool "$DB_PASSWORD"` arrives as a word that nothing else gives away.
static OWN: LazyLock<Vec<String>> = LazyLock::new(|| {
    let all = env::vars_os().filter_map(|(name, value)| {
        let value = value.into_string().ok()?;
        (value.len() >= VALUE_LENGTH && names_one(name.to_str()?)).then_some(value)
    });
    let mut all: Vec<_> = all.collect();
    // One may be a part of another.
    all.sort_by_key(|value| std::cmp::Reverse(value.len()));
    all
});

/// The words of a command without its secrets. What is hidden already stays as it is.
pub fn hide(words: &[String]) -> Vec<String> {
    hide_with(words, &OWN)
}

fn hide_with(words: &[String], values: &[String]) -> Vec<String> {
    let mut reader = Reader {
        values,
        ..Reader::default()
    };
    words.iter().map(|word| reader.word(word)).collect()
}

/// Reads a command from its first word to its last.
#[derive(Default)]
struct Reader<'v> {
    values: &'v [String],
    /// What stands next is a secret.
    is_next: bool,
    /// What stands next is the name of a variable, or a variable with its value.
    is_variable: bool,
    /// The last program that takes a secret behind one letter.
    letter: Option<Letter>,
    /// A program that takes one only once it is asked to log in.
    logs_in: bool,
}

/// An option of one letter behind which a program takes a secret.
#[derive(Clone, Copy)]
struct Letter {
    /// The letters that do it.
    any_of: &'static str,
    /// Whether the secret can be the next word. Otherwise it only stands in the same one.
    may_be_next: bool,
    /// Whether other letters may stand before it, as in `-su`.
    joins: bool,
}

const fn letter(any_of: &'static str) -> Letter {
    Letter {
        any_of,
        may_be_next: true,
        joins: false,
    }
}

impl Letter {
    fn of(program: &str) -> Option<Self> {
        let begins = |all: &[&str]| all.iter().any(|one| program.starts_with(one));
        Some(match program {
            "curl" => Self {
                joins: true,
                ..letter("uU")
            },
            "sshpass" => letter("p"),
            "redis-cli" => letter("a"),
            "zip" | "unzip" | "sqlcmd" => letter("P"),
            _ if begins(&["mongo"]) => letter("p"),
            _ if begins(&["ldap"]) => letter("w"),
            // Without the password in the same word they ask for it, and what follows is a database or a file.
            _ if begins(&["mysql", "mariadb", "7z"]) => Self {
                may_be_next: false,
                ..letter("p")
            },
            _ => return None,
        })
    }

    /// Where the secret begins in this word, which can be its end.
    fn begins_in(self, word: &str) -> Option<usize> {
        let letters = word.strip_prefix('-').filter(|its| !its.starts_with('-'))?;
        let at = letters.find(|c| self.any_of.contains(c))?;
        // The dash, and the letter itself.
        let begin = at + 2;
        ((at == 0 || self.joins) && (self.may_be_next || begin < word.len())).then_some(begin)
    }
}

impl Reader<'_> {
    fn word(&mut self, word: &str) -> String {
        if std::mem::take(&mut self.is_next) {
            // It can be the next option instead, and then a secret may follow that one.
            self.is_next = word.starts_with('-') && self.begins_in(word) == Some(word.len());
            return MARK.to_owned();
        }
        match self.begins_in(word) {
            Some(at) if at < word.len() => {
                self.is_next = false;
                in_place(&word[..at], self.values) + MARK
            }
            Some(_) => {
                self.is_next = true;
                word.to_owned()
            }
            None => in_place(word, self.values),
        }
    }

    /// From where on nothing of this word may be read. A word can be a whole script. Where a secret ends in there is
    /// for a shell to say, and a wrong guess would show the rest of it. So the rest of the script goes with it.
    fn begins_in(&mut self, word: &str) -> Option<usize> {
        let named = value_in(word);
        let mut at = 0;
        for part in word.split(|c: char| c.is_whitespace() || ";|&()<>\"'`".contains(c)) {
            let begin = at;
            // Each of the signs between two parts is one byte or a space of its own length.
            at += part.len();
            at += word[at..].chars().next().map_or(0, char::len_utf8);
            if part.is_empty() {
                continue;
            }
            if named.is_some_and(|named| named <= begin) {
                break;
            }
            if std::mem::take(&mut self.is_next) {
                // Only signs stand between a name and its value.
                let is_value = |to: &usize| !word[begin..*to].contains(is_of_a_name);
                return Some(named.filter(is_value).unwrap_or(begin));
            }
            if let Some(inside) = self.part(part) {
                if inside < part.len() {
                    let here = begin + inside;
                    return Some(named.map_or(here, |named| named.min(here)));
                }
                self.is_next = true;
            }
        }
        if named.is_none() && std::mem::take(&mut self.is_next) {
            return Some(word.len());
        }
        named
    }

    /// Where a secret begins in a part without spaces. Its end means that the next one is it.
    fn part(&mut self, part: &str) -> Option<usize> {
        let is_variable = std::mem::take(&mut self.is_variable);
        if let Some(begin) = self.letter.and_then(|letter| letter.begins_in(part)) {
            return Some(begin);
        }
        if part.starts_with('-') {
            self.is_variable = matches!(part, "-e" | "--env");
            return names_one(part).then_some(part.len());
        }
        let program = part.rsplit('/').next().unwrap_or(part);
        if let Some(letter) = Letter::of(program) {
            self.letter = Some(letter);
        }
        let logs_in = [
            "docker", "podman", "nerdctl", "buildah", "skopeo", "oras", "helm", "crane",
        ];
        self.logs_in |= logs_in.contains(&program);
        if self.logs_in && part == "login" {
            self.letter = Some(letter("p"));
        }
        let is_one = part.eq_ignore_ascii_case("bearer") || says_one(part);
        (is_one && !is_variable).then_some(part.len())
    }
}

fn is_of_a_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

/// Such as `--db-password`, `PGPASSWORD` and `apiKey`.
fn names_one(name: &str) -> bool {
    let name = name.trim_start_matches('-');
    if name.is_empty() || !name.chars().all(is_of_a_name) {
        return false;
    }
    let small = name.to_ascii_lowercase();
    let mut words = small.split(['-', '_', '.']);
    let last = words.clone().next_back().unwrap_or_default();
    if words.next() == Some("no") || PLACES.contains(&last) {
        return false;
    }
    let whole = small.replace(['-', '_', '.'], "");
    PARTS.iter().any(|part| whole.contains(part))
        || ENDS.iter().any(|end| whole.ends_with(end))
        || LAST.contains(&last)
}

/// Whether this word, which is no option, is followed by a secret, as in `password hunter2`. Fewer names say so than
/// before a sign, because this is also how people write of keys.
fn says_one(word: &str) -> bool {
    let small = word.to_ascii_lowercase();
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    small.chars().all(is_plain)
        && (PARTS
            .iter()
            .any(|part| small.replace(['-', '_'], "").contains(part))
            || ["token", "pwd"].contains(&small.as_str()))
        && names_one(&small)
}

/// Where the value begins of the first name in this text that says it holds a secret: `TOKEN=x`, `"password": "x"`,
/// `Authorization: x`.
fn value_in(text: &str) -> Option<usize> {
    let is_beside = |c: char| c.is_whitespace() || "\"'\\])".contains(c);
    text.match_indices(['=', ':']).find_map(|(at, _)| {
        let before = text[..at].trim_end_matches(is_beside);
        let name = before.rfind(|c| !is_of_a_name(c)).map_or(before, |end| {
            let sign = before[end..].chars().next().map_or(0, char::len_utf8);
            &before[end + sign..]
        });
        if !names_one(name) {
            return None;
        }
        let after = text[at + 1..].trim_start_matches(|c| is_beside(c) || "=:>".contains(c));
        Some(text.len() - after.len())
    })
}

/// Hides what gives itself away wherever it stands: the login in an address, a key by how it begins, and the values of
/// the variables.
fn in_place(text: &str, values: &[String]) -> String {
    let text = match text.find("-----BEGIN") {
        Some(at) if text[at..].contains("PRIVATE KEY") => format!("{}{MARK}", &text[..at]),
        _ => text.to_owned(),
    };
    let text = values
        .iter()
        .fold(text, |text, value| text.replace(value.as_str(), MARK));
    keys(&logins(&text))
}

/// `https://name:password@host`, and `https://token@host`.
fn logins(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + "://".len());
        out += before;
        let end = after.find(|c: char| c.is_whitespace() || "\"'`<>".contains(c));
        let (address, behind) = after.split_at(end.unwrap_or(after.len()));
        // The last one, because a password can hold the sign too.
        let login = address.rfind('@').map(|at| &address[..at]);
        let shown = match login.map(|login| (login, login.find(':'))) {
            Some((login, Some(colon))) => Some((login, &login[..=colon])),
            Some((login, None)) if !login.contains('/') && before.ends_with("http://") => {
                Some((login, ""))
            }
            Some((login, None)) if !login.contains('/') && before.ends_with("https://") => {
                Some((login, ""))
            }
            _ => None,
        };
        match shown {
            Some((login, shown)) => {
                out += shown;
                out += MARK;
                out += &address[login.len()..];
            }
            None => out += address,
        }
        rest = behind;
    }
    out + rest
}

fn keys(text: &str) -> String {
    let is_part = |c: char| is_of_a_name(c) || c == '+';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(begin) = rest.find(is_part) {
        let (before, after) = rest.split_at(begin);
        let (run, behind) = after.split_at(after.find(|c| !is_part(c)).unwrap_or(after.len()));
        out += before;
        out += if is_key(run) { MARK } else { run };
        rest = behind;
    }
    out + rest
}

fn is_key(run: &str) -> bool {
    let has = |text: &str, test: fn(&u8) -> bool| text.bytes().any(|b| test(&b));
    let is_known = run.len() >= KEY_LENGTH
        && has(run, u8::is_ascii_digit)
        && STARTS.iter().any(|start| run.starts_with(start));
    let is_random = |word: &str| {
        word.len() >= RANDOM_LENGTH
            && has(word, u8::is_ascii_lowercase)
            && has(word, u8::is_ascii_uppercase)
            && has(word, u8::is_ascii_digit)
    };
    is_known || run.split(['-', '_', '.']).any(is_random)
}

#[cfg(test)]
mod tests;
