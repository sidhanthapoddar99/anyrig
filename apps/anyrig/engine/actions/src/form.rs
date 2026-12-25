//! A start as somebody typed it into a form. The same rules read it that read the options of the command
//! line, and each refusal says which field it is about.

use anyrig_config::Config;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    server::Capacity,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    given,
    start::{self, How, Wanted},
};

/// One field of the form, under the name that it has there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Account,
    ServerType,
    Region,
    Capacity,
    Count,
    AtLeast,
    Time,
    TrafficOut,
    Name,
    Description,
    Project,
    Labels,
    MaxUsd,
}

impl Field {
    /// In the order of the form: what a start needs first, then what only helps to find the server again.
    pub const ALL: [Self; 13] = [
        Self::Account,
        Self::ServerType,
        Self::Region,
        Self::Capacity,
        Self::Count,
        Self::AtLeast,
        Self::Time,
        Self::TrafficOut,
        Self::Name,
        Self::Project,
        Self::Labels,
        Self::Description,
        Self::MaxUsd,
    ];

    /// What every screen calls it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::ServerType => "Type",
            Self::Region => "Region",
            Self::Capacity => "How it is paid",
            Self::Count => "How many",
            Self::AtLeast => "At least",
            Self::Time => "Time",
            Self::TrafficOut => "Traffic out",
            Self::Name => "Name",
            Self::Project => "Project",
            Self::Labels => "Labels",
            Self::Description => "What for",
            Self::MaxUsd => "Most to pay",
        }
    }

    /// What it is and how to write it.
    pub const fn help(self) -> &'static str {
        match self {
            Self::Account => "The account that pays. The word any lets anyrig choose among all.",
            Self::ServerType => {
                "The provider's own word for the machine, such as t3.small, or what it needs, such as cpus=8,mem=32G."
            }
            Self::Region => "Where it runs. Empty takes the account's region.",
            Self::Capacity => {
                "Spot costs less, and the provider may take the server back at any time."
            }
            Self::Count => {
                "How many servers of this kind, for one price and with one label. Empty starts one."
            }
            Self::AtLeast => {
                "How many of them will do. With fewer, none is started and none is kept. Empty needs all."
            }
            Self::Time => "How long until it ends by itself, such as 2h, 90m or 1h30m.",
            Self::TrafficOut => {
                "How much each server sends to the internet, such as 100G. All of its price is set aside from the start."
            }
            Self::Name => "A word to find it by. Empty makes one up from the type.",
            Self::Project => "Its cost counts for this project.",
            Self::Labels => {
                "To find it by, with a comma between two of them, such as run=7, team=red."
            }
            Self::Description => "A sentence for whoever sees it later.",
            Self::MaxUsd => {
                "Refuse the start when it could cost more dollars than this until its end."
            }
        }
    }
}

/// How each kind of capacity is called in a form.
pub const fn paid(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::OnDemand => "on demand",
        Capacity::Spot => "spot",
    }
}

/// The same for what a form can ask for. With either, anyrig takes the cheaper one.
pub const fn how_paid(how: How) -> &'static str {
    match how {
        How::OnDemand => paid(Capacity::OnDemand),
        How::Spot => paid(Capacity::Spot),
        How::Any => "whichever is cheaper",
    }
}

/// Everything that a form can ask for there.
pub const HOWS: [How; 3] = [How::OnDemand, How::Spot, How::Any];

/// A refusal, and the field that has to change. Nothing when no field helps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub field: Option<Field>,
    pub refusal: Refusal,
}

/// The texts of the fields. An empty one was left out, and the config fills it in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Form {
    pub account: String,
    pub server_type: String,
    pub region: String,
    /// On demand when nobody said it.
    pub capacity: Option<How>,
    /// Such as `3`.
    pub count: String,
    pub at_least: String,
    /// Such as `2h` or `90m`.
    pub time: String,
    /// What each server sends to the internet, such as `100G`.
    pub traffic_out: String,
    pub name: String,
    pub description: String,
    pub project: String,
    /// Such as `run=7, team=red`.
    pub labels: String,
    /// The most it may cost, in dollars.
    pub max_usd: String,
    /// The image or snapshot that it starts from, by its ID. Nobody types it: the quote puts the project's image here,
    /// so that the start takes the one that was seen and not a newer one.
    pub image: Option<RecordId>,
}

impl Wrong {
    pub(crate) fn at(field: Field, what: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            field: Some(field),
            refusal: Refusal::new(Cause::Usage, what, fix),
        }
    }

    /// What a provider or a limit refused, beside the field that a person changes then.
    pub(crate) fn told(refusal: Refusal) -> Self {
        let field = match refusal.cause {
            Cause::WrongRegion | Cause::NoCapacity | Cause::QuotaFull => Some(Field::ServerType),
            Cause::NoLogin
            | Cause::LoginExpired
            | Cause::NotAllowed
            | Cause::RateLimited
            | Cause::Unreachable
            | Cause::Unsupported => Some(Field::Account),
            Cause::CapReached | Cause::Usage => Some(Field::Time),
            _ => None,
        };
        Self { field, refusal }
    }
}

impl From<Refusal> for Wrong {
    fn from(refusal: Refusal) -> Self {
        Self {
            field: None,
            refusal,
        }
    }
}

impl Form {
    /// The text of a field. How it is paid is no text.
    pub fn text(&mut self, field: Field) -> Option<&mut String> {
        Some(match field {
            Field::Account => &mut self.account,
            Field::ServerType => &mut self.server_type,
            Field::Region => &mut self.region,
            Field::Capacity => return None,
            Field::Count => &mut self.count,
            Field::AtLeast => &mut self.at_least,
            Field::Time => &mut self.time,
            Field::TrafficOut => &mut self.traffic_out,
            Field::Name => &mut self.name,
            Field::Description => &mut self.description,
            Field::Project => &mut self.project,
            Field::Labels => &mut self.labels,
            Field::MaxUsd => &mut self.max_usd,
        })
    }

    /// What was typed, understood. A field that has to be there and is empty is refused here, in the words of
    /// a form.
    pub fn wanted(&self, config: &Config) -> Result<Wanted, Wrong> {
        let account = given(&self.account).or_else(|| config.defaults.account.clone());
        let Some(account) = account else {
            let (what, fix) = if config.accounts.is_empty() {
                (
                    "config.toml has no account yet",
                    "Write a table [accounts.<name>] with provider, profile and region into it",
                )
            } else {
                (
                    "No account was chosen",
                    "Choose the one that pays, or set defaults.account in config.toml",
                )
            };
            return Err(Wrong::at(Field::Account, what, fix));
        };
        let server_type = read(Field::ServerType, &self.server_type, given::word)?;
        if server_type.is_none() {
            return Err(Wrong::at(
                Field::ServerType,
                "No type of server was given",
                "Give the provider's own word for it, such as t3.small",
            ));
        }
        let region = read(Field::Region, &self.region, given::word)?;
        let has_region = |name| {
            let its = config.accounts.get(name);
            let project = config.project.as_ref();
            its.is_none_or(|account| account.region.is_some())
                || project.is_some_and(|project| project.region.is_some())
        };
        if region.is_none() && !has_region(&account) {
            return Err(Wrong::at(
                Field::Region,
                format!("No region was given, and account {account} has none"),
                format!("Give one, or set accounts.{account}.region in config.toml"),
            ));
        }
        let count = read(Field::Count, &self.count, given::number)?;
        let at_least = read(Field::AtLeast, &self.at_least, given::number)?;
        // Somebody who writes 1 wants a server like any other, and no group of one.
        let count = count.filter(|count| *count != 1 || at_least.is_some());
        let size = start::size(count, at_least)?;
        let labels = self.labels.split(',').map(str::trim);
        let labels = labels
            .filter(|one| !one.is_empty())
            .map(|one| given::label(one).map_err(|why| not_so(Field::Labels, one, &why)));
        Ok(Wanted {
            account: Some(account),
            server_type,
            region,
            how: self.capacity.unwrap_or_default(),
            time: read(Field::Time, &self.time, given::time)?,
            traffic_out_gib: read(Field::TrafficOut, &self.traffic_out, given::traffic)?,
            max_usd: read(Field::MaxUsd, &self.max_usd, given::dollars)?,
            key: None,
            name: read(Field::Name, &self.name, given::name)?,
            description: read(Field::Description, &self.description, given::word)?,
            project: read(Field::Project, &self.project, given::word)?,
            labels: labels.collect::<Result<_, _>>()?,
            size,
            from: self.image.clone(),
        })
    }
}

fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The field's value, or nothing when it was left empty.
pub(crate) fn read<T>(
    field: Field,
    text: &str,
    rule: fn(&str) -> Result<T, String>,
) -> Result<Option<T>, Wrong> {
    let Some(text) = given(text) else {
        return Ok(None);
    };
    let read = rule(&text).map(Some);
    read.map_err(|why| not_so(field, &text, &why))
}

/// The rules say either what is wrong or how to write it.
fn not_so(field: Field, text: &str, why: &str) -> Wrong {
    match why.strip_prefix("write it ") {
        Some(how) => Wrong::at(
            field,
            format!("“{text}” cannot be understood"),
            format!("Write it {how}"),
        ),
        None => Wrong::at(
            field,
            format!("“{text}” cannot be used: {why}"),
            "Give another one, or leave it empty",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Config {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("config.toml");
        anyrig_base::files::write_private(&path, text.as_bytes()).expect("written");
        Config::read(&path, &["fake"]).expect("a config")
    }

    const WORK: &str =
        "defaults.account = \"work\"\n[accounts.work]\nprovider = \"fake\"\nprofile = \"p\"\n";

    fn wrong(form: &Form, config: &Config) -> (Option<Field>, String) {
        let wrong = form.wanted(config).expect_err("a refusal");
        (wrong.field, wrong.refusal.message)
    }

    #[test]
    fn a_refusal_names_the_field_that_has_to_change() {
        let form = Form {
            server_type: "t3.small".to_owned(),
            region: "here".to_owned(),
            ..Form::default()
        };
        let config = config(WORK);
        let wanted = form.wanted(&config).expect("all that it needs");
        assert_eq!(wanted.account.as_deref(), Some("work"));
        assert_eq!((wanted.time, wanted.name), (None, None));
        type Change = fn(&mut Form);
        let cases: [(Field, Change); 14] = [
            (Field::ServerType, |form| form.server_type = " ".to_owned()),
            (Field::Region, |form| form.region = String::new()),
            (Field::Count, |form| form.count = "a few".to_owned()),
            (Field::Count, |form| form.count = "0".to_owned()),
            (Field::Count, |form| form.count = "51".to_owned()),
            (Field::AtLeast, |form| {
                (form.count, form.at_least) = ("3".to_owned(), "4".to_owned());
            }),
            (Field::AtLeast, |form| form.at_least = "2".to_owned()),
            (Field::Time, |form| form.time = "2".to_owned()),
            (Field::TrafficOut, |form| {
                form.traffic_out = "100".to_owned();
            }),
            (Field::Name, |form| {
                form.name = "rec_00000000000000000000000000".to_owned();
            }),
            (Field::Description, |form| {
                form.description = "a\tb".to_owned()
            }),
            (Field::Project, |form| form.project = "a".repeat(300)),
            (Field::Labels, |form| form.labels = "run=7, team".to_owned()),
            (Field::MaxUsd, |form| form.max_usd = "$5".to_owned()),
        ];
        for (field, change) in cases {
            let mut form = form.clone();
            change(&mut form);
            assert_eq!(wrong(&form, &config).0, Some(field), "{form:?}");
        }
        assert_eq!(
            wrong(&form, &Config::default()),
            (
                Some(Field::Account),
                "config.toml has no account yet".to_owned()
            )
        );
    }

    #[test]
    fn labels_stand_behind_each_other_with_a_comma() {
        let form = Form {
            server_type: "t".to_owned(),
            region: "r".to_owned(),
            labels: " run=7 ,team=red, ".to_owned(),
            ..Form::default()
        };
        let labels = form.wanted(&config(WORK)).expect("a form").labels;
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(labels, [pair("run", "7"), pair("team", "red")]);
    }
}
