//! What an account of the config says beyond its fields: where its OAuth client lies, and which accounts can still be
//! used when something else in the file is wrong.

use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
};

use crate::{Account, Config, file::text_of};

/// The provider whose sign-in goes through an OAuth client of the person's own.
const WITH_A_CLIENT: &str = "google-colab";

impl Account {
    /// The client file with the home folder written out.
    pub fn client(&self) -> Option<PathBuf> {
        let file = self.client_file.as_ref()?;
        let in_home = file.strip_prefix("~").ok().zip(env::home_dir());
        Some(in_home.map_or_else(|| file.clone(), |(rest, home)| home.join(rest)))
    }

    /// What is wrong with the client file as the config names it, and how to put it right.
    pub(crate) fn check_client(&self) -> Result<(), (String, String)> {
        let Some(file) = &self.client_file else {
            return Ok(());
        };
        if self.provider != WITH_A_CLIENT {
            let what = format!("means nothing at {}", self.provider);
            let fix = "Remove it. Only a google-colab account has an OAuth client of its own";
            return Err((what, fix.to_owned()));
        }
        if !file.is_absolute() && !file.starts_with("~") {
            let what = "is no whole path, so it would mean another file in each folder";
            let fix = "Give the whole path of the file with your own OAuth client of the type Desktop, such as \
                       ~/.config/colab-client.json";
            return Err((what.to_owned(), fix.to_owned()));
        }
        Ok(())
    }
}

/// Each account of the file that is right by itself.
pub(crate) fn all_right(path: &Path, providers: &[&str]) -> Option<BTreeMap<String, Account>> {
    let text = text_of(path).ok()??;
    let mut file: toml::Table = toml::from_str(&text).ok()?;
    let toml::Value::Table(all) = file.remove("accounts")? else {
        return None;
    };
    let mut accounts = BTreeMap::new();
    for (name, table) in all {
        let Ok(account) = table.try_into::<Account>() else {
            continue;
        };
        let one = Config {
            accounts: BTreeMap::from([(name.clone(), account.clone())]),
            ..Config::default()
        };
        if one.check(path, providers).is_ok() {
            accounts.insert(name, account);
        }
    }
    Some(accounts)
}
