//! `config.toml` in the home: the person's accounts, caps, own servers and defaults.
//!
//! The file is safe to edit by hand. A key anyrig does not know is an error, so nobody believes in a cap
//! that is not there, and anything that looks like a login is refused, because logins stay in each
//! provider's own config.

mod account;
mod edit;
mod fields;
mod images;
mod money;
pub mod own;
mod place;
mod project;
mod secret;
mod table;

use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
};

use anyrig_base::files;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, de};

pub use fields::{CLOCKS, FIELDS, Field, Kind, THEMES};
pub use images::OwnImage;
pub use money::{Credits, OWN_RATE, Rates};
pub use own::OwnServer;
pub use project::{Place, Project};

/// The hours a server gets when nobody names a number, and the most it may ever get at once.
const DEFAULT_HOURS: u32 = 4;
const MOST_HOURS: u32 = 24;
/// The minutes after which a server may be called idle. Fewer would point out every pause between two commands,
/// and a server runs no longer than a day at once.
const LEAST_IDLE: u32 = 15;
const MOST_IDLE: u32 = 24 * 60;
/// The label with which nobody is told that a server does nothing, such as one that waits for work. Only the
/// person can give it: a project file that has it is refused, because it would hide a server that costs money.
pub const IDLE_OK: (&str, &str) = ("idle-ok", "yes");
/// The latest date that something kept may get at once, in days from now: when nobody names a number, and at
/// most.
const KEEP_DAYS: u32 = 90;
const MOST_KEEP_DAYS: u32 = 365;

/// The whole file, with every default filled in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub defaults: Defaults,
    pub caps: Caps,
    pub rates: Rates,
    pub credits: Credits,
    pub update: Update,
    pub usage: Usage,
    pub tui: Tui,
    pub catalog: Catalog,
    pub accounts: BTreeMap<String, Account>,
    pub servers: BTreeMap<String, OwnServer>,
    /// The images that the person builds. A project may name one of these and never an ID, so a project from
    /// somebody else cannot choose what a server starts from.
    pub images: BTreeMap<String, OwnImage>,
    /// The project file in force. It is no part of this file, and whoever reads both puts it here.
    #[serde(skip)]
    pub project: Option<Project>,
    /// The line of each value in the file, by its full key.
    #[serde(skip)]
    lines: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Defaults {
    /// The name of an account in this file.
    pub account: Option<String>,
    /// How long a server runs when nobody says.
    pub hours: u32,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            account: None,
            hours: DEFAULT_HOURS,
        }
    }
}

/// The most this person spends, over all accounts and projects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Caps {
    #[serde(deserialize_with = "dollars")]
    pub day: Option<Usd>,
    #[serde(deserialize_with = "dollars")]
    pub month: Option<Usd>,
    /// The latest end a server may have, in hours from now.
    pub hours: u32,
    /// The latest date a bucket, a snapshot or an image may have, in days from now. It is moved again and again
    /// where something has to last, so that nobody forgets it.
    pub keep_days: u32,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            day: None,
            month: None,
            hours: MOST_HOURS,
            keep_days: KEEP_DAYS,
        }
    }
}

/// Whether anyrig tells the person about a newer version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Update {
    /// Look for one at most once a day, after a command, in a terminal. It never installs anything.
    pub look: bool,
}

impl Default for Update {
    fn default() -> Self {
        Self { look: true }
    }
}

/// How anyrig looks at the servers that run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Usage {
    /// See how busy each open server is: every few minutes while the background service watches it, and once a
    /// minute at the server of a command.
    pub watch: bool,
    /// How long a server has to do nothing until it is called idle.
    pub idle_minutes: u32,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            watch: true,
            idle_minutes: 60,
        }
    }
}

/// What anyrig keeps of the providers' prices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Catalog {
    /// Read the prices of each account's own region again when they are old, while a service of anyrig runs.
    pub refresh: bool,
}

impl Default for Catalog {
    fn default() -> Self {
        Self { refresh: true }
    }
}

/// How the terminal UI looks and behaves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Tui {
    /// One of `THEMES`.
    pub theme: String,
    /// One of `CLOCKS`.
    pub clock: String,
    pub mouse: bool,
}

impl Default for Tui {
    fn default() -> Self {
        Self {
            theme: THEMES[0].to_owned(),
            clock: CLOCKS[0].to_owned(),
            mouse: true,
        }
    }
}

/// One account at a provider. It points at the provider's own login and never holds it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub provider: String,
    /// The name of the login in the provider's own config, such as an AWS profile.
    pub profile: String,
    pub region: Option<String>,
    #[serde(default, deserialize_with = "dollars")]
    pub day: Option<Usd>,
    #[serde(default, deserialize_with = "dollars")]
    pub month: Option<Usd>,
    /// The most units in a month, where the account pays in units and not in dollars, such as compute units. It
    /// counts beside the dollars and never in place of them.
    #[serde(default)]
    pub units: Option<u32>,
    /// Where the file of the person's own OAuth client of the type Desktop lies, for a Google Colab account. The file
    /// stays where it is, and of what stands in it only the public ID of the client is ever read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_file: Option<PathBuf>,
}

/// One value in force, and where it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Setting {
    pub key: String,
    pub value: serde_json::Value,
    /// The line in `config.toml`, or nothing when it is anyrig's default.
    pub line: Option<usize>,
    /// Whether the value is an amount of money, in millionths of a US dollar.
    pub money: bool,
}

/// The word that means every account, so that no account can have it as its name.
const ANY_ACCOUNT: &str = "any";

/// The names of the values that hold money, in every table of the file.
const MONEY: [&str; 4] = ["day", "month", "usd_per_hour", "colab-unit"];

/// The largest amount, in dollars. Every answer holds money as a number of millionths, and a reader of JSON
/// counts exactly only up to 2^53. Above that a screen would show another amount, or none.
const MOST_DOLLARS: u64 = 9_007_199_254;

/// An amount of dollars, as a person writes it.
enum Amount {
    Good(Usd),
    TooMuch,
    Wrong,
}

impl Amount {
    fn of(text: &str) -> Self {
        // Digits that do not fit are too many of them, and not a wrong amount.
        let too_long = || {
            let whole = text.split_once('.').map_or(text, |(whole, _)| whole);
            whole.trim_start_matches('0').len() > 10
                && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        };
        match Usd::parse(text) {
            Some(usd) if usd.micros() <= MOST_DOLLARS * 1_000_000 => Self::Good(usd),
            Some(_) => Self::TooMuch,
            None if too_long() => Self::TooMuch,
            None => Self::Wrong,
        }
    }
}

/// Reads an amount of dollars exactly as it was written: `20`, `0.35` or `"0.35"`.
fn dollars<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Usd>, D::Error> {
    struct Dollars;
    impl de::Visitor<'_> for Dollars {
        type Value = Option<Usd>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an amount of US dollars, such as 20 or 0.35")
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
            self.visit_str(&value.to_string())
        }

        fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
            self.visit_str(&value.to_string())
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
            match Amount::of(value) {
                Amount::Good(usd) => Ok(Some(usd)),
                Amount::TooMuch => Err(E::custom(format!(
                    "this is more than anyrig can count, which is {MOST_DOLLARS} dollars"
                ))),
                Amount::Wrong => Err(E::invalid_value(de::Unexpected::Str(value), &self)),
            }
        }
    }
    deserializer.deserialize_any(Dollars)
}

impl Config {
    /// Reads the file, or gives the defaults when there is none. `providers` are the names an account may
    /// use.
    pub fn read(path: &Path, providers: &[&str]) -> Result<Self, Refusal> {
        match text_of(path)? {
            None => Ok(Self::default()),
            Some(text) => Self::parse(&text, path, providers),
        }
    }

    /// What can be read of the file, for work on what runs already: an error in it must not keep a person away from
    /// that. Only the accounts count there, because they say how to reach a provider. It never decides about a start.
    pub fn to_look(path: &Path, providers: &[&str]) -> Self {
        let whole = Self::read(path, providers);
        whole.unwrap_or_else(|_| Self {
            accounts: account::all_right(path, providers).unwrap_or_default(),
            ..Self::default()
        })
    }

    /// The same config with the project file that is in force at this place, when there is one.
    pub fn in_project(
        mut self,
        place: Option<&Place>,
        providers: &[&str],
    ) -> Result<Self, Refusal> {
        self.project = match place {
            Some(place) => place.read(providers)?,
            None => None,
        };
        Ok(self)
    }

    fn parse(text: &str, path: &Path, providers: &[&str]) -> Result<Self, Refusal> {
        // The parser's own report quotes the line it stopped at, which may hold a secret, so only its
        // message and the line's number are used.
        let wrong = |e: &toml::de::Error| {
            let line = e.span().map(|span| place::line(text, span.start));
            error(
                path,
                line,
                e.message().lines().next().unwrap_or_default(),
                "Correct that line",
            )
        };
        let tree = toml::de::DeTable::parse(text).map_err(|e| wrong(&e))?;
        let mut lines = BTreeMap::new();
        for value in place::values(text, tree.get_ref()) {
            if let Some(what) = secret::found(&value.key, value.text.as_deref()) {
                return Err(error(
                    path,
                    Some(value.line),
                    &format!("`{}` {what}, and anyrig never keeps a login", value.key),
                    "Remove it, and change it at the provider if others could read it. Name the \
                     provider's own profile instead: profile = \"<its name>\"",
                ));
            }
            lines.insert(value.key, value.line);
        }
        let config: Self = toml::from_str(text).map_err(|e| wrong(&e))?;
        let config = Self { lines, ..config };
        config.check(path, providers)?;
        Ok(config)
    }

    /// Whether the file would still be right with one more own server.
    pub fn with_server(
        &self,
        name: &str,
        server: &OwnServer,
        path: &Path,
        providers: &[&str],
    ) -> Result<(), Refusal> {
        let mut config = self.clone();
        config.servers.insert(name.to_owned(), server.clone());
        config.check(path, providers)
    }

    /// What the file's shape alone cannot say.
    fn check(&self, path: &Path, providers: &[&str]) -> Result<(), Refusal> {
        let wrong = |key: &str, what: String, fix: String| {
            Err(error(
                path,
                self.lines.get(key).copied(),
                &format!("`{key}` {what}"),
                &fix,
            ))
        };
        for (name, account) in &self.accounts {
            if !providers.contains(&account.provider.as_str()) {
                let key = format!("accounts.{name}.provider");
                let what = format!("names no provider anyrig knows: {}", account.provider);
                return wrong(&key, what, format!("Use one of: {}", providers.join(", ")));
            }
            if let Err((what, fix)) = account.check_client() {
                return wrong(&format!("accounts.{name}.client_file"), what, fix);
            }
        }
        // The word stands for every account where somebody asks for one.
        if self.accounts.contains_key(ANY_ACCOUNT) {
            return wrong(
                &format!("accounts.{ANY_ACCOUNT}.provider"),
                format!(
                    "belongs to an account called {ANY_ACCOUNT}, and that word means all of them"
                ),
                "Give the account another name".to_owned(),
            );
        }
        // A record names the provider and the profile, so of two such accounts one would get what both
        // spend, and the cap of the other would never fill.
        let mut logins = BTreeMap::new();
        for (name, account) in &self.accounts {
            if let Some(first) = logins.insert((&account.provider, &account.profile), name) {
                let key = format!("accounts.{name}.profile");
                let what = format!("names the same login as `accounts.{first}.profile`");
                let fix = format!("Keep one of the two: [accounts.{first}] or [accounts.{name}]");
                return wrong(&key, what, fix);
            }
        }
        if let Some((key, what, fix)) = self.wrong_server() {
            return wrong(&key, what, fix);
        }
        if let Some(name) = &self.defaults.account
            && !self.accounts.contains_key(name)
        {
            let what = format!("names an account that is not in this file: {name}");
            return wrong(
                "defaults.account",
                what,
                format!("Add a table [accounts.{name}], or name another"),
            );
        }
        for (key, word, words) in [
            ("tui.theme", &self.tui.theme, THEMES),
            ("tui.clock", &self.tui.clock, CLOCKS),
        ] {
            if !words.contains(&word.as_str()) {
                let fix = format!("Use one of: {}", words.join(", "));
                return wrong(key, format!("is {word}"), fix);
            }
        }
        for (key, hours) in [
            ("defaults.hours", self.defaults.hours),
            ("caps.hours", self.caps.hours),
        ] {
            if hours == 0 || hours > MOST_HOURS {
                let fix = format!(
                    "Use 1 to {MOST_HOURS}. A server that needs longer is extended while it runs"
                );
                return wrong(key, format!("is {hours}"), fix);
            }
        }
        if let Some(what) = self.credits.wrong() {
            let fix = "Use 1 to 365. A credit is spoken of so many days before it expires";
            return wrong("credits.warn_days", what, fix.to_owned());
        }
        if let Some(what) = self.rates.wrong() {
            let fix = "Give what one unit is worth to you, such as 0.05, or leave it out for the list price. To go by \
                       units alone, set the most units in a month: units under the account's name in [accounts]";
            return wrong("rates.colab-unit", what, fix.to_owned());
        }
        let idle = self.usage.idle_minutes;
        if !(LEAST_IDLE..=MOST_IDLE).contains(&idle) {
            let fix = format!("Use {LEAST_IDLE} to {MOST_IDLE} minutes");
            return wrong("usage.idle_minutes", format!("is {idle}"), fix);
        }
        if self.caps.keep_days == 0 || self.caps.keep_days > MOST_KEEP_DAYS {
            let what = format!("is {}", self.caps.keep_days);
            let fix = format!(
                "Use 1 to {MOST_KEEP_DAYS}. What has to last longer gets a later date again and again"
            );
            return wrong("caps.keep_days", what, fix);
        }
        images::check(self, wrong)?;
        if self.defaults.hours > self.caps.hours {
            let what = format!(
                "is {}, over caps.hours, which is {}",
                self.defaults.hours, self.caps.hours
            );
            return wrong(
                "defaults.hours",
                what,
                "Lower it, or raise caps.hours".to_owned(),
            );
        }
        Ok(())
    }

    /// The account of this login: its name in the file, and what the file says about it. No two accounts
    /// share a login.
    pub fn account_of(&self, provider: &str, profile: &str) -> Option<(&str, &Account)> {
        self.accounts
            .iter()
            .find(|(_, its)| its.provider == provider && its.profile == profile)
            .map(|(name, its)| (name.as_str(), its))
    }

    /// The project file in force, when the server with this project belongs to it.
    pub fn project_of(&self, project: Option<&str>) -> Option<&Project> {
        let is_it = |its: &&Project| Some(its.name.as_str()) == project;
        self.project.as_ref().filter(is_it)
    }

    /// Every value in force, and where it came from.
    pub fn settings(&self) -> Vec<Setting> {
        fn walk(
            key: &str,
            value: serde_json::Value,
            lines: &BTreeMap<String, usize>,
            out: &mut Vec<Setting>,
        ) {
            match value {
                serde_json::Value::Object(map) => {
                    for (name, value) in map {
                        let key = if key.is_empty() {
                            name
                        } else {
                            format!("{key}.{name}")
                        };
                        walk(&key, value, lines, out);
                    }
                }
                value => out.push(Setting {
                    key: key.to_owned(),
                    value,
                    line: lines.get(key).copied(),
                    money: key
                        .rsplit_once('.')
                        .is_some_and(|(_, name)| MONEY.contains(&name)),
                }),
            }
        }
        let mut out = Vec::new();
        let all = serde_json::to_value(self).unwrap_or_default();
        walk("", all, &self.lines, &mut out);
        out
    }
}

/// The file's text, and nothing when there is no file.
fn text_of(path: &Path) -> Result<Option<String>, Refusal> {
    let Some(bytes) = files::read_private(path)? else {
        return Ok(None);
    };
    String::from_utf8(bytes).map(Some).map_err(|_| {
        error(
            path,
            None,
            "it is not text in UTF-8",
            "Save it again as UTF-8",
        )
    })
}

fn error(path: &Path, line: Option<usize>, what: &str, fix: &str) -> Refusal {
    let place = line.map_or_else(String::new, |line| format!(":{line}"));
    Refusal::new(
        Cause::Config,
        format!("{}{place}: {what}", path.display()),
        fix,
    )
}

#[cfg(test)]
mod tests;
