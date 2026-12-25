//! Everything that can cost money on the accounts, whoever started it. It is only for looking: nothing here is
//! changed, written down or offered for ending, because a tag proves nothing.

mod known;

use std::{collections::BTreeSet, time::Duration};

use anyrig_base::home::Home;
use anyrig_config::Config;
use anyrig_provider_contract::{Seen, Thing};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    words::plain,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use self::known::Known;
use crate::{
    Providers,
    ask::{Ask, at_once},
    run,
};

/// How long one region of an account may take. All of them are asked at the same time.
pub const LIMIT: Duration = Duration::from_secs(60);

/// What one account holds in the regions that answered. What stands in another region is not seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Holding {
    /// The account's name in the config.
    pub account: String,
    pub provider: String,
    /// The regions that answered.
    pub regions: Vec<String>,
    /// The regions that were asked and gave no answer. There may be more in them.
    pub unseen: Vec<String>,
    pub things: Vec<Held>,
    /// Why there may be more: what the first region without an answer said.
    pub problem: Option<Refusal>,
}

impl Holding {
    /// What nobody could look into: the whole account, or some of its regions.
    pub fn not_seen(&self) -> String {
        if self.regions.is_empty() {
            return self.account.clone();
        }
        format!("{} of {}", self.unseen.join(" and "), self.account)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Held {
    pub kind: Kind,
    /// The provider's own ID.
    pub id: String,
    pub name: Option<String>,
    pub whose: Whose,
    /// The same in words.
    pub whose_text: String,
    /// The server of this computer that it is, or belongs to.
    pub server: Option<RecordId>,
    pub project: Option<String>,
    pub region: String,
    pub server_type: Option<String>,
    /// The provider's own word, such as `running` or `stopped`.
    pub state: String,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
    /// The end that its start planned, as its tag says. An extension does not change it.
    #[schemars(with = "Option<String>")]
    pub planned_end: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Server,
    /// A disk that no server holds. It bills until somebody deletes it.
    Disk,
    Address,
    Snapshot,
    Image,
    Bucket,
    /// It holds others together, and may hold a server that nobody sees yet.
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Whose {
    /// This computer started it.
    Ours,
    /// It carries the tag of an anyrig, and this computer knows nothing of it.
    OtherAnyrig,
    /// It carries the tag of a server of this computer, and it is not that server.
    CopiedTag,
    /// It carries the tag of a server whose record nobody can read.
    CannotTell,
    /// It carries no tag of anyrig.
    SomebodyElse,
}

impl Kind {
    pub const fn word(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Disk => "disk",
            Self::Address => "address",
            Self::Snapshot => "snapshot",
            Self::Image => "image",
            Self::Bucket => "bucket",
            Self::Group => "group",
        }
    }
}

impl Whose {
    pub const ALL: [Self; 5] = [
        Self::Ours,
        Self::OtherAnyrig,
        Self::CopiedTag,
        Self::CannotTell,
        Self::SomebodyElse,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Ours => "this computer",
            Self::OtherAnyrig => "another anyrig",
            Self::CopiedTag => "a copied tag",
            Self::CannotTell => "cannot tell",
            Self::SomebodyElse => "not anyrig",
        }
    }

    /// Who can end it, in a sentence.
    pub const fn means(self) -> &'static str {
        match self {
            Self::Ours => {
                "This computer started it. End a server under Servers, Running, and delete the rest under Storage."
            }
            Self::OtherAnyrig => "Another computer with anyrig started it. End it there.",
            Self::CopiedTag => {
                "It carries the tag of a server of this computer, and it is another one. anyrig never ends it."
            }
            Self::CannotTell => {
                "A record of this computer cannot be read, so nobody can tell. See Health, Problems."
            }
            Self::SomebodyElse => "Something else started it. End it where it was started.",
        }
    }
}

/// Asks every account at once, or the one with this name, and waits no longer than `limit` for any region.
pub fn list(
    providers: Providers,
    home: &Home,
    config: &Config,
    only: Option<&str>,
    limit: Duration,
) -> Result<Vec<Holding>, Refusal> {
    if let Some(name) = only
        && !config.accounts.contains_key(name)
    {
        return Err(crate::types::no_account(config, name));
    }
    let known = Known::read(home)?;
    let accounts = config.accounts.iter();
    let accounts: Vec<_> = accounts
        .filter(|(name, _)| only.is_none_or(|only| only == name.as_str()))
        .map(|(name, account)| (name, account, known.regions(account)))
        .collect();
    // Each region by itself, so that one that fails or says nothing hides no server in another.
    let asks = accounts.iter().flat_map(|(name, account, regions)| {
        let title = (providers.title)(&account.provider);
        regions.iter().map(move |region| {
            let whom = format!("{title} for account {name} in {region}");
            let (home, region, account) = (home.clone(), region.clone(), (*account).clone());
            let ask: Ask<Vec<Seen>> = Box::new(move || {
                let provider = (providers.open)(&account.provider, &account.profile, home.root())?;
                run(async { Ok(provider.everything(&region).await?) })
            });
            (whom, ask)
        })
    });
    let mut answers = at_once(asks.collect(), limit).into_iter();
    let holding = |(name, account, asked): (&String, &anyrig_config::Account, BTreeSet<String>)| {
        let (mut regions, mut unseen, mut seen) = (Vec::new(), Vec::new(), Vec::new());
        let mut problem = asked.is_empty().then(|| {
            Refusal::new(
                Cause::Usage,
                format!("Account {name} has no region, so nobody knows where to look"),
                format!("Set accounts.{name}.region in config.toml"),
            )
        });
        for (region, answer) in asked.into_iter().zip(&mut answers) {
            match answer {
                Ok(its) => {
                    seen.extend(its.into_iter().map(|one| (region.clone(), one)));
                    regions.push(region);
                }
                Err(why) => {
                    problem.get_or_insert(why);
                    unseen.push(region);
                }
            }
        }
        let held = |(region, seen): (String, Seen)| {
            let (whose, server) = known.whose(&account.provider, &seen);
            // Ours goes by the name that the person gave it. The provider only has its ID as a name.
            let is_server = whose == Whose::Ours && seen.thing == Thing::Server;
            let ours = known.records.sound.iter();
            let ours = ours.filter(|record| is_server && Some(&record.id) == server.as_ref());
            let ours = ours.map(|record| record.name.clone()).next().or_else(|| {
                let record = known.kept_record(&account.provider, &seen);
                record.map(|record| record.name.clone())
            });
            // Anybody on the account can write a name or a tag.
            let word = |word: Option<String>| word.map(|word| plain(&word));
            Held {
                kind: match seen.thing {
                    Thing::Server => Kind::Server,
                    Thing::Disk => Kind::Disk,
                    Thing::Address => Kind::Address,
                    Thing::Snapshot => Kind::Snapshot,
                    Thing::Image => Kind::Image,
                    Thing::Bucket => Kind::Bucket,
                    Thing::Group => Kind::Group,
                },
                id: plain(&seen.id),
                name: ours.or_else(|| word(seen.name)),
                whose,
                whose_text: whose.word().to_owned(),
                server,
                project: word(seen.project),
                region,
                server_type: word(seen.server_type),
                state: plain(&seen.state),
                started_at: seen.started_at,
                planned_end: seen.planned_end,
            }
        };
        let mut things: Vec<_> = seen.into_iter().map(held).collect();
        things.sort_by(|a, b| (a.started_at, &a.id).cmp(&(b.started_at, &b.id)));
        Holding {
            account: name.clone(),
            provider: account.provider.clone(),
            regions,
            unseen,
            things,
            problem,
        }
    };
    Ok(accounts.into_iter().map(holding).collect())
}
