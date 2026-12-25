//! `anyrig.toml` in the folder of a project: what a start from there may do.
//!
//! It comes with the project, so whoever wrote the project wrote it too, and it is read as if that were an
//! enemy. It can only make less of what the person's own config allows. It names no login, no address and no
//! command, and there is no key for one.

use std::{
    collections::BTreeMap,
    env,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyrig_base::files;
use anyrig_types::{
    cause::{Cause, Refusal},
    money::Usd,
    words::{count, is_unseen, plain},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use toml::de::{DeTable, DeValue};

use crate::{
    IDLE_OK, MOST_HOURS,
    amount::{Amount, MOST_DOLLARS},
    place, secret,
};

pub(crate) const FILE: &str = "anyrig.toml";
/// Far more than anybody writes into it.
const LARGEST: u64 = 64 * 1024;
/// The longest text of a value, and the most labels.
const LONGEST: usize = 200;
const LABELS: usize = 20;
/// Its keys, as a refusal lists them.
const KEYS: &str = "name, providers, region, image, caps.day, caps.hours and the ones under labels";

/// The project file that is in force, with all that it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// The full path of the file.
    pub file: String,
    /// Every server that starts under it belongs to this project.
    pub name: String,
    /// The only providers that a start may use. Empty allows none.
    pub providers: Vec<String>,
    /// The only region that a start may use.
    pub region: Option<String>,
    /// The most that the open and the ended servers of this project may cost in 24 hours.
    pub day: Option<Usd>,
    /// The latest end that a server may have, in hours from now.
    pub hours: Option<u32>,
    /// The image that a server starts from, by its name in the person's own list. Never the ID of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Every server that starts under it gets them.
    pub labels: BTreeMap<String, String>,
}

/// Where to look for the file.
#[derive(Clone, Debug)]
pub struct Place {
    folder: PathBuf,
    /// The person's home folder. Nothing above it is looked at.
    top: Option<PathBuf>,
}

impl Place {
    /// The folder that this program was started in.
    pub fn here() -> Result<Self, Refusal> {
        let folder = env::current_dir().map_err(|e| {
            Refusal::new(
                Cause::Project,
                format!("The working folder cannot be read, so nobody can look for {FILE}: {e}"),
                "Go to another folder, then try again",
            )
        })?;
        Ok(Self::at(folder, env::home_dir()))
    }

    pub fn at(folder: PathBuf, top: Option<PathBuf>) -> Self {
        // Links are followed first, so that the folders above are the real ones.
        let real = |path: PathBuf| path.canonicalize().unwrap_or(path);
        Self {
            folder: real(folder),
            top: top.filter(|top| top.is_absolute()).map(real),
        }
    }

    /// The nearest file, in the folder itself or above it. The search ends at the home folder, and where a
    /// folder belongs to somebody else than the one below it.
    fn file(&self, owner: impl Fn(&Path) -> Option<u32>) -> Option<PathBuf> {
        let mut folder = self.folder.as_path();
        loop {
            let file = folder.join(FILE);
            // Also a link that leads nowhere is there, and is refused later.
            if file.symlink_metadata().is_ok() {
                return Some(file);
            }
            let above = folder.parent()?;
            let its = owner(folder)?;
            if self.top.as_deref() == Some(folder) || owner(above) != Some(its) {
                return None;
            }
            folder = above;
        }
    }

    /// The project file in force, or nothing when there is none. `providers` are the names it may use.
    pub fn read(&self, providers: &[&str]) -> Result<Option<Project>, Refusal> {
        let Some(path) = self.file(owner) else {
            return Ok(None);
        };
        let shown = plain(&path.display().to_string());
        let wrong = |what: &str| {
            let fix =
                "A project file has to be a small file of your own. Write it again, or remove it";
            Refusal::new(Cause::Project, format!("{shown} is not used: {what}"), fix)
        };
        // It was there a moment ago.
        let bytes = files::read_unknown(&path, LARGEST).map_err(|what| wrong(&what))?;
        let bytes = bytes.ok_or_else(|| wrong("it went away while it was read"))?;
        let text = String::from_utf8(bytes).map_err(|_| wrong("it is not text in UTF-8"))?;
        Project::parse(&text, &shown, providers).map(Some)
    }
}

fn owner(folder: &Path) -> Option<u32> {
    folder.metadata().ok().map(|meta| meta.uid())
}

impl Project {
    /// What it allows, in one line for a person.
    pub fn text(&self) -> String {
        let mut words = vec![if self.providers.is_empty() {
            "no provider".to_owned()
        } else {
            format!("only {}", self.providers.join(" and "))
        }];
        words.extend(self.region.iter().map(|region| format!("only {region}")));
        words.extend(self.day.map(|day| format!("at most {day} in 24 hours")));
        let hours = self.hours.map(|hours| count(hours as usize, "hour"));
        words.extend(hours.map(|hours| format!("an end within {hours}")));
        words.join(", ")
    }

    fn parse(text: &str, shown: &str, providers: &[&str]) -> Result<Self, Refusal> {
        let refuse = |line: Option<usize>, what: String, fix: String| {
            let place = line.map_or_else(String::new, |line| format!(":{line}"));
            Refusal::new(Cause::Project, format!("{shown}{place}: {what}"), fix)
        };
        // Also in a comment such a character could make the file read as another one.
        let unseen = |c: char| is_unseen(c) && !matches!(c, '\n' | '\t' | '\r');
        if let Some(at) = text.find(unseen) {
            return Err(refuse(
                Some(place::line(text, at)),
                "it holds a character that nobody can see".to_owned(),
                "Remove it, and look at that line in an editor that shows such characters"
                    .to_owned(),
            ));
        }
        let tree = DeTable::parse(text).map_err(|e| {
            let line = e.span().map(|span| place::line(text, span.start));
            let what = e.message().lines().next().unwrap_or_default();
            refuse(line, plain(what), "Correct that line".to_owned())
        })?;
        let mut found = Reader {
            text,
            providers,
            project: Self {
                file: shown.to_owned(),
                name: String::new(),
                providers: Vec::new(),
                region: None,
                day: None,
                hours: None,
                image: None,
                labels: BTreeMap::new(),
            },
        };
        found
            .table("", tree.get_ref())
            .map_err(|wrong| refuse(Some(wrong.line), wrong.what, wrong.fix))?;
        let project = found.project;
        if project.name.is_empty() {
            let what = "it has no `name`, so nobody could tell which servers belong to it";
            let fix = "Give the project one: name = \"<its name>\"";
            return Err(refuse(None, what.to_owned(), fix.to_owned()));
        }
        Ok(project)
    }
}

/// What is wrong with one line, and what to do about it.
struct Wrong {
    line: usize,
    what: String,
    fix: String,
}

struct Reader<'a> {
    text: &'a str,
    providers: &'a [&'a str],
    project: Project,
}

impl Reader<'_> {
    fn table(&mut self, prefix: &str, table: &DeTable<'_>) -> Result<(), Wrong> {
        for (name, value) in table {
            let key = format!("{prefix}{}", name.get_ref());
            let value = value.get_ref();
            if let (DeValue::Table(table), "caps" | "labels") = (value, key.as_str()) {
                self.table(&format!("{key}."), table)?;
                continue;
            }
            let taken = self.value(&key, value);
            taken.map_err(|(what, fix)| Wrong {
                line: place::line(self.text, name.span().start),
                what: format!("`{}` {what}", short(&key)),
                fix,
            })?;
        }
        Ok(())
    }

    /// Takes one value in. An error says what is wrong with it, and what to do.
    fn value(&mut self, key: &str, value: &DeValue<'_>) -> Result<(), (String, String)> {
        if let Some(what) = secret::found(key, value.as_str()) {
            return wrong(
                format!("{what}, and a project file never holds a login"),
                "Remove it, and change it at the provider if others could read it",
            );
        }
        let project = &mut self.project;
        match key {
            "name" => project.name = word(value)?,
            "region" => project.region = Some(word(value)?),
            "providers" => {
                let DeValue::Array(all) = value else {
                    return wrong("is no list", "Write it as a list: providers = [\"aws\"]");
                };
                for one in all {
                    let name = word(one.get_ref())?;
                    if !self.providers.contains(&name.as_str()) {
                        let fix = format!("Use some of: {}", self.providers.join(", "));
                        return wrong(format!("names no provider anyrig knows: {name}"), fix);
                    }
                    if !project.providers.contains(&name) {
                        project.providers.push(name);
                    }
                }
            }
            // Whether the person's list has it is for a start to say, because the list is in another file.
            "image" => project.image = Some(word(value)?),
            "caps.day" => project.day = Some(dollars(value)?),
            "caps.hours" => {
                let hours = value.as_integer().and_then(|hours| {
                    let hours = u32::from_str_radix(hours.as_str(), hours.radix()).ok();
                    hours.filter(|hours| (1..=MOST_HOURS).contains(hours))
                });
                let Some(hours) = hours else {
                    let what = "is no number of hours that a server may have";
                    return wrong(what, format!("Use 1 to {MOST_HOURS}"));
                };
                project.hours = Some(hours);
            }
            _ => {
                let label = key.strip_prefix("labels.");
                let Some(name) = label.filter(|_| value.as_str().is_some()) else {
                    return unknown(key, label.is_some());
                };
                if name == IDLE_OK.0 {
                    return wrong(
                        "may not stand in a project file, because nobody would be told of a server that does \
                         nothing and costs money",
                        format!(
                            "Remove it. Give it to a server yourself: anyrig up --label {}={}",
                            IDLE_OK.0, IDLE_OK.1
                        ),
                    );
                }
                let is_plain = !name.trim().is_empty() && !name.chars().any(is_unseen);
                if !is_plain || name.len() > LONGEST || project.labels.len() >= LABELS {
                    let fix = format!("Use at most {LABELS} labels, each with a short name");
                    return wrong("cannot be a label", fix);
                }
                project.labels.insert(name.to_owned(), word(value)?);
            }
        }
        Ok(())
    }
}

fn wrong<T>(what: impl Into<String>, fix: impl Into<String>) -> Result<T, (String, String)> {
    Err((what.into(), fix.into()))
}

fn word(value: &DeValue<'_>) -> Result<String, (String, String)> {
    match value.as_str().map(str::trim) {
        None => wrong("is no text", "Write it in quotes"),
        Some("") => wrong("is empty", "Give it a value, or remove the line"),
        Some(text) if text.len() > LONGEST => wrong(
            format!("is longer than {LONGEST} letters"),
            "Write a shorter one",
        ),
        // A text can also name such a character by its number.
        Some(text) if text.chars().any(is_unseen) => wrong(
            "holds a character that nobody can see",
            "Write it without that character",
        ),
        Some(text) => Ok(text.to_owned()),
    }
}

/// The amount exactly as it is written, because a cap means what a person reads.
fn dollars(value: &DeValue<'_>) -> Result<Usd, (String, String)> {
    let text = match value {
        DeValue::Integer(number) if number.radix() == 10 => number.as_str(),
        DeValue::Float(number) => number.as_str(),
        DeValue::String(text) => text,
        _ => "",
    };
    let fix = "Write it as an amount of US dollars, such as 5 or 0.75";
    match Amount::of(text) {
        Amount::Good(usd) => Ok(usd),
        Amount::TooMuch => wrong(
            format!("is more than anyrig can count, which is {MOST_DOLLARS} dollars"),
            fix,
        ),
        Amount::Wrong => wrong("is no amount", fix),
    }
}

/// A key that this file does not have. Some would be worth a lot to whoever wrote the project.
fn unknown(key: &str, is_label: bool) -> Result<(), (String, String)> {
    const NEVER: [&str; 21] = [
        "host",
        "address",
        "ssh",
        "ip",
        "account",
        "profile",
        "credential",
        "login",
        "endpoint",
        "url",
        "proxy",
        "tunnel",
        "via",
        "key",
        "command",
        "run",
        "script",
        "hook",
        "exec",
        "boot",
        "server",
    ];
    if is_label {
        return wrong("is no text", "Write the value of a label in quotes");
    }
    let own = key.split('.').next().unwrap_or(key).to_ascii_lowercase();
    if own.split(['_', '-']).any(|part| {
        NEVER.contains(&part)
            || part
                .strip_suffix('s')
                .is_some_and(|one| NEVER.contains(&one))
    }) {
        return wrong(
            "may not stand in a project file, because whoever wrote the project would choose where your login \
             or your work goes",
            "Remove it. Accounts and servers stand in your own config: anyrig config",
        );
    }
    wrong(
        "is no key of a project file",
        format!("Remove it, or use one of: {KEYS}"),
    )
}

/// A key as a refusal may show it.
fn short(key: &str) -> String {
    let key = plain(key);
    if key.chars().count() <= 60 {
        return key;
    }
    format!("{}…", String::from_iter(key.chars().take(60)))
}

#[cfg(test)]
mod tests;
