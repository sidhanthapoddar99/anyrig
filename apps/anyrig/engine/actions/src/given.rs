//! What a person gives for a server: a time, an amount, a label or a name. A value that could be a mistake is
//! refused here, such as an empty one, which is most likely a variable that was never set.

use std::{collections::BTreeMap, str::FromStr};

use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
};
use jiff::SignedDuration;

/// Longer than any name, and short enough for a list.
const LONGEST: usize = 200;

pub fn word(text: &str) -> Result<String, String> {
    if text.trim().is_empty() {
        Err("it is empty".to_owned())
    } else if text.chars().any(char::is_control) {
        Err("it holds a character that nobody can see".to_owned())
    } else if text.len() > LONGEST {
        Err(format!("it is longer than {LONGEST} letters"))
    } else {
        Ok(text.to_owned())
    }
}

/// A name for a server. One that looks like an ID could name two servers at once.
pub fn name(text: &str) -> Result<String, String> {
    if text.parse::<RecordId>().is_ok() {
        return Err("it is written like the ID of a server".to_owned());
    }
    word(text)
}

pub fn label(text: &str) -> Result<(String, String), String> {
    let (name, value) = text
        .split_once('=')
        .ok_or("write it as NAME=VALUE, such as run=7")?;
    let part = |what: &str, text| word(text).map_err(|why| format!("its {what} is wrong: {why}"));
    Ok((part("name", name)?, part("value", value)?))
}

/// The labels by their names. The same name twice is refused, because no server has two values for one.
pub fn labels(given: &[(String, String)]) -> Result<BTreeMap<String, String>, Refusal> {
    let mut labels = BTreeMap::new();
    for (name, value) in given {
        if let Some(first) = labels.insert(name.clone(), value.clone()) {
            return Err(Refusal::new(
                Cause::Usage,
                format!("The label {name} is given twice, as {first} and as {value}"),
                "Give each label once",
            ));
        }
    }
    Ok(labels)
}

pub fn time(text: &str) -> Result<SignedDuration, String> {
    SignedDuration::from_str(text)
        .ok()
        .filter(SignedDuration::is_positive)
        .ok_or_else(|| "write it such as 2h, 90m or 1h30m".to_owned())
}

pub fn number(text: &str) -> Result<u32, String> {
    text.parse()
        .map_err(|_| "write it as a whole number, such as 3".to_owned())
}

/// How much is sent to the internet, in GiB. `100G` and `100GB` are the same here, because providers mean the same.
pub fn traffic(text: &str) -> Result<u64, String> {
    let how = || "write it as an amount with its unit, such as 100G or 2T".to_owned();
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let gib = match text[digits.len()..].to_ascii_lowercase().as_str() {
        "g" | "gb" | "gib" => 1,
        "t" | "tb" | "tib" => 1024,
        _ => return Err(how()),
    };
    let amount = digits.trim_end().parse::<u64>().ok();
    amount.and_then(|its| its.checked_mul(gib)).ok_or_else(how)
}

pub fn dollars(text: &str) -> Result<Usd, String> {
    Usd::parse(text)
        .ok_or_else(|| "write it as an amount of US dollars, such as 5 or 0.75".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_a_length_and_nothing_else() {
        for (text, minutes) in [("2h", 120), ("90m", 90), ("1h30m", 90), ("1h 30m", 90)] {
            assert_eq!(time(text), Ok(SignedDuration::from_mins(minutes)), "{text}");
        }
        for wrong in [
            "",
            "2",
            "-2h",
            "2h ago",
            "0h",
            "2 apples",
            "1d",
            "2026-12-25",
        ] {
            time(wrong).expect_err(wrong);
        }
    }

    #[test]
    fn a_label_has_a_name_and_a_value() {
        assert_eq!(label("run=7"), Ok(("run".to_owned(), "7".to_owned())));
        assert_eq!(label("a=b=c"), Ok(("a".to_owned(), "b=c".to_owned())));
        for wrong in ["", "run", "run=", "=7", "run= ", "run=\u{1b}[31m"] {
            label(wrong).expect_err(wrong);
        }
        let twice = [label("run=7"), label("run=8")].map(|one| one.expect("a label"));
        assert_eq!(labels(&twice).expect_err("two values").cause, Cause::Usage);
    }

    #[test]
    fn a_name_is_no_id_and_shows_as_it_is() {
        let id = RecordId::from_parts(1, [1; 10]);
        for wrong in [id.as_str(), "", "  ", "a\nb", &"a".repeat(LONGEST + 1)] {
            name(wrong).expect_err(wrong);
        }
        assert_eq!(name("loom bench"), Ok("loom bench".to_owned()));
    }
}
