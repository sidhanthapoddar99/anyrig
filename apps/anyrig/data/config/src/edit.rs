//! Changing one setting in the file and leaving everything else as the person wrote it: the order, the
//! comments and the blank lines.

use std::path::Path;

use anyrig_base::{files, home::Home, lock::Lock};
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::{Config, FIELDS, Field, Kind, error, text_of};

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
        let _lock = Lock::wait(&home.lock("config"))?;
        let text = text_of(&path)?.unwrap_or_default();
        Self::parse(&text, &path, providers)?;
        let text = edited(&text, field, new, &path)?;
        let config = Self::parse(&text, &path, providers)?;
        files::write_private(&path, text.as_bytes())?;
        Ok(config)
    }
}

fn edited(text: &str, field: &Field, new: &Value, path: &Path) -> Result<String, Refusal> {
    let wrong = |what: &str| error(path, None, what, "Correct the file by hand");
    let mut file: DocumentMut = text
        .parse()
        .map_err(|_| wrong("it could not be read for a change"))?;
    let (table, name) = field
        .key
        .split_once('.')
        .ok_or_else(|| Refusal::internal("A setting has no table"))?;
    let new = item(field, new)?;
    if new.is_some() && !file.contains_key(table) {
        file.insert(table, Item::Table(Table::new()));
    }
    let Some(place) = file.get_mut(table) else {
        return Ok(text.to_owned());
    };
    let place = place
        .as_table_like_mut()
        .ok_or_else(|| wrong(&format!("`{table}` is not a table")))?;
    match new {
        None => {
            place.remove(name);
        }
        Some(new) => match place.get_mut(name).and_then(Item::as_value_mut) {
            // The comment behind the old value stays.
            Some(old) => {
                let around = old.decor().clone();
                *old = new;
                *old.decor_mut() = around;
            }
            None => {
                place.insert(name, value(new));
            }
        },
    }
    Ok(file.to_string())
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
        // Kept as text unless it is a whole number, because a decimal number in the file may lose a digit.
        (Kind::Dollars, Value::String(_) | Value::Number(_)) => {
            let text = new
                .as_str()
                .map_or_else(|| new.to_string(), |text| text.trim().to_owned());
            match (Usd::parse(&text), text.parse::<i64>()) {
                (Some(_), Ok(whole)) => whole.into(),
                (Some(_), Err(_)) => text.into(),
                (None, _) => return refused("an amount of US dollars, such as 20 or 0.35"),
            }
        }
        (Kind::Switch, _) => return refused("true or false"),
        (Kind::Account, _) => return refused("the name of an account"),
        (Kind::Hours { most }, _) => return refused(&format!("1 to {most} hours")),
        (Kind::Dollars, _) => return refused("an amount of US dollars, such as 20 or 0.35"),
    }))
}

#[cfg(test)]
mod tests {
    use std::fs;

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
