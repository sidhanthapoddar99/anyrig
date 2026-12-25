//! Changing one setting in the file. Only the bytes of that setting change, so everything else stays as the
//! person wrote it: the order, the comments, the blank lines and the kind of line ends.

use std::{ops::Range, path::Path};

use anyrig_base::{files, home::Home, lock::Lock};
use anyrig_types::cause::{Cause, Refusal};
use serde_json::Value;
use toml_edit::{Document, Item, TableLike};

use crate::{
    Config, FIELDS, Field, Kind,
    amount::{Amount, MOST_DOLLARS},
    file::{error, text_of},
};

/// How often a change starts over because the file changed under it.
pub(crate) const TRIES: usize = 5;

impl Config {
    /// Writes one setting, or removes it when `new` is null, so that anyrig's default counts again. The
    /// file is read back as a whole before it is written: a change that would make it wrong is refused, and
    /// the file stays as it was.
    pub fn change(
        home: &Home,
        providers: &[&str],
        key: &str,
        new: &Value,
    ) -> Result<Self, Refusal> {
        Self::change_while(home, providers, key, new, || {})
    }

    /// `meanwhile` runs between reading the file and writing it, where an editor may save it too. The lock
    /// stops only other programs of anyrig.
    fn change_while(
        home: &Home,
        providers: &[&str],
        key: &str,
        new: &Value,
        mut meanwhile: impl FnMut(),
    ) -> Result<Self, Refusal> {
        let path = home.config();
        let field = FIELDS
            .iter()
            .find(|field| field.key == key)
            .ok_or_else(|| {
                Refusal::new(
                    Cause::NotFound,
                    format!("No screen can change a setting called {key}"),
                    format!("Change it in {}", path.display()),
                )
            })?;
        let new = item(field, new)?;
        let _lock = Lock::wait(&home.lock("config"))?;
        for _ in 0..TRIES {
            let old = text_of(&path)?;
            let text = old.as_deref().unwrap_or_default();
            Self::parse(text, &path, providers)?;
            let text = edited(text, field, new.as_ref(), &path)?;
            let config = Self::parse(&text, &path, providers)?;
            meanwhile();
            if files::replace_private(&path, old.as_deref().map(str::as_bytes), text.as_bytes())? {
                return Ok(config);
            }
        }
        Err(error(
            &path,
            None,
            "another program writes it all the time, so nothing was changed",
            "Wait until that program is done, and try again",
        ))
    }
}

fn edited(
    text: &str,
    field: &Field,
    new: Option<&toml_edit::Value>,
    path: &Path,
) -> Result<String, Refusal> {
    let wrong = |what: &str| error(path, None, what, "Correct the file by hand");
    let unread = || wrong("it could not be read for a change");
    let file = Document::parse(text).map_err(|_| unread())?;
    let (table, name) = field
        .key
        .split_once('.')
        .ok_or_else(|| Refusal::internal("A setting has no table"))?;
    let Some(place) = file.as_table().get(table) else {
        return Ok(new.map_or_else(
            || text.to_owned(),
            |new| {
                let gap = if text.trim().is_empty() { "" } else { "\n" };
                with_lines(text, text.len(), &format!("{gap}[{table}]\n{name} = {new}"))
            },
        ));
    };
    if let Item::Value(inline) = place {
        // It stands within one line, such as `caps = { day = 20 }`, and holds no comments.
        let mut inline = inline
            .as_inline_table()
            .cloned()
            .ok_or_else(|| wrong(&format!("`{table}` is not a table")))?;
        match new {
            Some(new) => drop(inline.insert(name, new.clone())),
            None => drop(inline.remove(name)),
        }
        inline.decor_mut().clear();
        return put(text, place.span().ok_or_else(unread)?, &inline.to_string()).ok_or_else(unread);
    }
    let entries = place
        .as_table_like()
        .ok_or_else(|| wrong(&format!("`{table}` is not a table")))?;
    let old = entries.get_key_value(name);
    match (old, new) {
        (None, None) => Ok(text.to_owned()),
        // The comment behind the old value stays.
        (Some((_, old)), Some(new)) => {
            put(text, old.span().ok_or_else(unread)?, &new.to_string()).ok_or_else(unread)
        }
        // The whole line goes, with the comment behind the value. What stands above it is not about this
        // value alone, so it stays.
        (Some((key, old)), None) => {
            let (key, old) = (key.span().zip(old.span())).ok_or_else(unread)?;
            let lines = start_of_line(text, key.start)..end_of_line(text, old.end);
            put(text, lines, "").ok_or_else(unread)
        }
        (None, Some(new)) => {
            let (after, is_dotted) = last_of(entries, place).ok_or_else(unread)?;
            let table = if is_dotted {
                format!("{table}.")
            } else {
                String::new()
            };
            Ok(with_lines(
                text,
                end_of_line(text, after),
                &format!("{table}{name} = {new}"),
            ))
        }
    }
}

/// Where the last line of a table ends, and whether its lines name the table, such as `caps.day = 20`.
fn last_of(entries: &dyn TableLike, place: &Item) -> Option<(usize, bool)> {
    let last = entries
        .iter()
        .filter_map(|(_, one)| one.span())
        .map(|at| at.end)
        .max();
    let head = place.as_table().filter(|table| !table.is_dotted());
    match head {
        Some(head) => Some((last.unwrap_or(head.span()?.start), false)),
        None => last.map(|last| (last, true)),
    }
}

pub(crate) fn put(text: &str, at: Range<usize>, new: &str) -> Option<String> {
    Some([text.get(..at.start)?, new, text.get(at.end..)?].concat())
}

/// Puts whole lines at `at`, which is the start of a line or the end of the file. They end as the other
/// lines of the file do.
pub(crate) fn with_lines(text: &str, at: usize, lines: &str) -> String {
    let (before, after) = text.split_at(at);
    let open = !before.is_empty() && !before.ends_with('\n');
    let new = format!("{}{lines}\n", if open { "\n" } else { "" });
    let is_windows = text
        .split_once('\n')
        .is_some_and(|(first, _)| first.ends_with('\r'));
    let new = if is_windows {
        new.replace('\n', "\r\n")
    } else {
        new
    };
    [before, &new, after].concat()
}

pub(crate) fn start_of_line(text: &str, at: usize) -> usize {
    // The mark that some editors put before the first line belongs to the file and not to that line.
    let first = if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    text[..at].rfind('\n').map_or(first, |end| end + 1)
}

/// The start of the next line, or the end of the file.
pub(crate) fn end_of_line(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |end| at + end + 1)
}

/// The value as the file holds it, and nothing for null.
fn item(field: &Field, new: &Value) -> Result<Option<toml_edit::Value>, Refusal> {
    let refused = |takes: &str| {
        Err(Refusal::new(
            Cause::Usage,
            format!("{} takes {takes}, and not {new}", field.key),
            "Give another value",
        ))
    };
    Ok(Some(match (field.kind, new) {
        (_, Value::Null) => return Ok(None),
        (Kind::Switch, Value::Bool(on)) => (*on).into(),
        (Kind::Choice { of }, Value::String(word)) if of.contains(&word.as_str()) => word.into(),
        (Kind::Choice { of }, _) => return refused(&format!("one of: {}", of.join(", "))),
        (Kind::Account, Value::String(name)) => name.into(),
        (Kind::Hours { most }, Value::Number(hours)) => match hours.as_i64() {
            Some(hours) if (1..=i64::from(most)).contains(&hours) => hours.into(),
            _ => return refused(&format!("1 to {most} hours")),
        },
        (Kind::Minutes { least, most }, Value::Number(minutes)) => match minutes.as_i64() {
            Some(minutes) if (i64::from(least)..=i64::from(most)).contains(&minutes) => {
                minutes.into()
            }
            _ => return refused(&format!("{least} to {most} minutes")),
        },
        // Kept as text unless it is a whole number, because a decimal number in the file may lose a digit.
        (Kind::Dollars, Value::String(_) | Value::Number(_)) => {
            let text = new
                .as_str()
                .map_or_else(|| new.to_string(), |text| text.trim().to_owned());
            match (Amount::of(&text), text.parse::<i64>()) {
                (Amount::Good(_), Ok(whole)) => whole.into(),
                (Amount::Good(_), Err(_)) => text.into(),
                (Amount::TooMuch, _) => return refused(&format!("at most {MOST_DOLLARS} dollars")),
                (Amount::Wrong, _) => {
                    return refused("an amount of US dollars, such as 20 or 0.35");
                }
            }
        }
        (Kind::Switch, _) => return refused("true or false"),
        (Kind::Account, _) => return refused("the name of an account"),
        (Kind::Hours { most }, _) => return refused(&format!("1 to {most} hours")),
        (Kind::Minutes { least, most }, _) => {
            return refused(&format!("{least} to {most} minutes"));
        }
        (Kind::Dollars, _) => return refused("an amount of US dollars, such as 20 or 0.35"),
    }))
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    use anyrig_types::money::Usd;
    use serde_json::json;

    use super::*;

    const PROVIDERS: &[&str] = &["aws"];
    const FILE: &str = "# my caps\n[caps]\nday = 20 # not more\n\n[accounts.work]\nprovider = \"aws\"\nprofile = \"work\"\n";

    fn home(text: &str) -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        files::write_private(&home.config(), text.as_bytes()).expect("written");
        (dir, home)
    }

    #[test]
    fn changes_one_value_and_nothing_else() {
        let (_dir, home) = home(FILE);
        let config = Config::change(&home, PROVIDERS, "caps.day", &json!("0.35")).expect("changed");
        assert_eq!(config.caps.day, Usd::parse("0.35"));
        assert_eq!(
            fs::read_to_string(home.config()).expect("read"),
            FILE.replace("20", "\"0.35\"")
        );
        Config::change(&home, PROVIDERS, "caps.day", &json!(20)).expect("changed back");
        assert_eq!(fs::read_to_string(home.config()).expect("read"), FILE);
    }

    #[test]
    fn makes_a_table_that_is_missing_and_removes_a_value() {
        let (_dir, home) = home(FILE);
        let config =
            Config::change(&home, PROVIDERS, "tui.theme", &json!("light")).expect("changed");
        assert_eq!(config.tui.theme, "light");
        Config::change(&home, PROVIDERS, "defaults.account", &json!("work")).expect("changed");
        let config =
            Config::change(&home, PROVIDERS, "caps.day", &Value::Null).expect("the default");
        assert_eq!(config.caps.day, None);
        assert_eq!(config.defaults.account.as_deref(), Some("work"));
        assert!(
            fs::read_to_string(home.config())
                .expect("read")
                .starts_with("# my caps\n[caps]\n")
        );
    }

    /// What the file holds after one change.
    fn after(text: &str, key: &str, new: &Value) -> String {
        let (_dir, home) = home(text);
        Config::change(&home, PROVIDERS, key, new).expect(text);
        fs::read_to_string(home.config()).expect("read")
    }

    #[test]
    fn a_value_that_goes_takes_only_its_own_line() {
        for (text, key, left) in [
            (
                "[caps]\n# Never over 20: the card is shared.\n# month = 400\nday = 20 # hard\nhours = 12\n",
                "caps.day",
                "[caps]\n# Never over 20: the card is shared.\n# month = 400\nhours = 12\n",
            ),
            (
                "# All of my own.\n\n# shared card\ncaps.day = 20 # hard\n",
                "caps.day",
                "# All of my own.\n\n# shared card\n",
            ),
            (
                "[caps]\nmonth = 400\n# the last one\n  day = \"0.35\"\n\n# how it looks\n[tui]\nmouse = true\n",
                "caps.day",
                "[caps]\nmonth = 400\n# the last one\n\n# how it looks\n[tui]\nmouse = true\n",
            ),
            ("# mine\n[caps]\nday = 20", "caps.day", "# mine\n[caps]\n"),
            (
                "# mine\ncaps = { day = 20, month = 400 } # both\n",
                "caps.day",
                "# mine\ncaps = { month = 400 } # both\n",
            ),
        ] {
            assert_eq!(after(text, key, &Value::Null), left);
        }
    }

    #[test]
    fn a_new_value_stands_with_its_table() {
        for (text, key, new, all) in [
            ("", "caps.day", json!(20), "[caps]\nday = 20\n"),
            (
                "[caps] # mine\n\n[tui]\nmouse = true",
                "caps.day",
                json!(20),
                "[caps] # mine\nday = 20\n\n[tui]\nmouse = true",
            ),
            (
                "[caps]\nday = 20 # hard\n\n# how it looks\n[tui]\nmouse = true\n",
                "caps.month",
                json!("99.5"),
                "[caps]\nday = 20 # hard\nmonth = \"99.5\"\n\n# how it looks\n[tui]\nmouse = true\n",
            ),
            (
                "caps.day = 20\n# how it looks\ntui.mouse = true\n",
                "caps.month",
                json!(400),
                "caps.day = 20\ncaps.month = 400\n# how it looks\ntui.mouse = true\n",
            ),
            (
                "caps = { day = 20 } # hard\n",
                "caps.month",
                json!(400),
                "caps = { day = 20, month = 400 } # hard\n",
            ),
            (
                "tui.mouse = true\n# the end",
                "caps.day",
                json!(20),
                "tui.mouse = true\n# the end\n\n[caps]\nday = 20\n",
            ),
        ] {
            assert_eq!(after(text, key, &new), all);
        }
    }

    #[test]
    fn line_ends_and_the_mark_at_the_start_stay() {
        let text = "\u{feff}# mine\r\n[caps]\r\nday = 20 # hard\r\n";
        assert_eq!(
            after(text, "caps.day", &json!(30)),
            text.replace("20", "30")
        );
        assert_eq!(
            after(text, "caps.month", &json!(400)),
            format!("{text}month = 400\r\n")
        );
        assert_eq!(
            after(text, "tui.mouse", &json!(false)),
            format!("{text}\r\n[tui]\r\nmouse = false\r\n")
        );
        assert_eq!(
            after("\u{feff}caps.day = 20\r\n", "caps.day", &Value::Null),
            "\u{feff}"
        );
    }

    #[test]
    fn what_an_editor_saves_meanwhile_is_never_lost() {
        let (_dir, home) = home(FILE);
        let theirs = FILE.replace("# my caps", "# my caps\n# and a new line");
        let mut saves = 1;
        let save = || {
            if saves > 0 {
                saves -= 1;
                fs::write(home.config(), &theirs).expect("saved");
            }
        };
        Config::change_while(&home, PROVIDERS, "caps.day", &json!(30), save).expect("changed");
        let now = || fs::read_to_string(home.config()).expect("read");
        assert_eq!(now(), theirs.replace("20", "30"));

        // A program that never stops writing keeps what it wrote.
        let mut count = 0;
        let save = || {
            count += 1;
            fs::write(home.config(), format!("# {count}\n{FILE}")).expect("saved");
        };
        let refusal = Config::change_while(&home, PROVIDERS, "caps.day", &json!(30), save)
            .expect_err("never still");
        assert!(refusal.message.contains("another program"), "{refusal:?}");
        assert_eq!(now(), format!("# {TRIES}\n{FILE}"));
    }

    #[test]
    fn a_file_closed_to_writing_stays_as_it_is() {
        let (_dir, home) = home(FILE);
        let mode = |bits| {
            fs::set_permissions(home.config(), fs::Permissions::from_mode(bits)).expect("chmod");
        };
        mode(0o400);
        let refusal = Config::change(&home, PROVIDERS, "caps.day", &json!(30)).expect_err("closed");
        assert_eq!(
            refusal.fix,
            format!(
                "Open it if anyrig may change it: chmod 600 {}",
                home.config().display()
            )
        );
        assert_eq!(fs::read_to_string(home.config()).expect("read"), FILE);
        let left = fs::read_dir(home.root()).expect("read").count();
        mode(0o600);
        Config::change(&home, PROVIDERS, "caps.day", &json!(30)).expect("open again");
        assert_eq!(fs::read_dir(home.root()).expect("read").count(), left);
    }

    #[test]
    fn an_amount_that_no_screen_can_show_is_refused() {
        let (_dir, home) = home(FILE);
        for amount in [
            json!(9_007_199_255_u64),
            json!("9007199254.1"),
            json!("99999999999999999999"),
        ] {
            let refusal =
                Config::change(&home, PROVIDERS, "caps.day", &amount).expect_err("too much");
            assert!(
                refusal.message.contains("at most 9007199254 dollars"),
                "{refusal:?}"
            );
        }
        Config::change(&home, PROVIDERS, "caps.day", &json!(9_007_199_254_u64)).expect("the most");
    }

    #[test]
    fn a_wrong_change_leaves_the_file_as_it_was() {
        let (_dir, home) = home(FILE);
        for (key, new) in [
            ("caps.day", json!("-1")),
            ("caps.day", json!(true)),
            ("caps.hours", json!(25)),
            ("caps.hours", json!(2)), // under the default hours, which are 4
            ("defaults.account", json!("nobody")),
            ("tui.theme", json!("pink")),
            ("tui.mouse", json!("yes")),
            ("accounts.work.profile", json!("other")),
        ] {
            Config::change(&home, PROVIDERS, key, &new).expect_err(key);
            assert_eq!(fs::read_to_string(home.config()).expect("read"), FILE);
        }
    }

    #[test]
    fn every_field_is_in_the_config_and_can_go_back_to_its_default() {
        let (_dir, home) = home("");
        let config = Config::default();
        let keys: Vec<_> = config.settings().into_iter().map(|one| one.key).collect();
        for field in FIELDS {
            assert!(keys.iter().any(|key| key == field.key), "{}", field.key);
            Config::change(&home, PROVIDERS, field.key, &Value::Null).expect(field.key);
        }
    }
}
