//! Everything that can cost money on the accounts, whoever started it. It is only for looking: nothing here is
//! changed, written down or offered for ending, because a tag proves nothing.

use std::{collections::BTreeSet, time::Duration};

use anyrig_base::{home::Home, proof::Found, proof::Proof};
use anyrig_config::Config;
use anyrig_provider_contract::{Seen, Thing};
use anyrig_store::{Records, Store};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    record::Record,
    words::plain,
};
use jiff::Timestamp;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Providers,
    ask::{Ask, at_once, within},
    run,
    share::{Heard, Question, ask_once},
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
    /// Why this is an old answer, and how old.
    pub old: Option<String>,
}

impl Holding {
    /// What was looked into. Nothing when no region answered.
    pub fn looked_in(&self) -> Option<String> {
        let regions = self.regions.join(" and ");
        (!regions.is_empty()).then(|| format!("{regions} of {}", self.account))
    }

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
    /// The end that its start planned, as its tag says. An extension does not always change it.
    #[schemars(with = "Option<String>")]
    pub planned_end: Option<Timestamp>,
    pub bytes: Option<u64>,
    /// What the provider itself says that an hour of it costs. Nothing is not known, and never free.
    pub price_per_hour: Option<Usd>,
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
            Self::Ours => "This computer started it. End it under Servers, Running.",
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

/// What this computer knows of its own servers.
struct Known {
    records: Records,
    proofs: Vec<Proof>,
    /// Proofs that nobody can read.
    broken: Vec<RecordId>,
}

impl Known {
    fn read(home: &Home) -> Result<Self, Refusal> {
        // The proofs first: a start writes its record before its proof, so none of them looks unknown then.
        let (mut proofs, mut broken) = (Vec::new(), Vec::new());
        for id in home.proofs()? {
            match Proof::read(home, &id)? {
                Found::Whole(proof) => proofs.push(*proof),
                Found::Unreadable => broken.push(id),
                Found::Missing => {}
            }
        }
        Ok(Self {
            records: Store::open(home)?.list(false)?,
            proofs,
            broken,
        })
    }

    /// Whose it is, by the IDs that the provider gave when this computer asked for it. The tag alone never
    /// makes a thing ours.
    fn whose(&self, provider: &str, seen: &Seen) -> (Whose, Option<RecordId>) {
        let is_in = |id: Option<&String>, parts: &[String]| {
            id == Some(&seen.id) || parts.contains(&seen.id)
        };
        let made = |record: &&Record| {
            let server = record
                .server()
                .filter(|_| record.account.provider == provider);
            server.is_some_and(|server| is_in(server.provider_id.as_ref(), &server.parts))
        };
        if let Some(record) = self.records.sound.iter().find(made) {
            return (Whose::Ours, Some(record.id.clone()));
        }
        let proved = |proof: &&Proof| {
            let made = proof.made.as_ref().filter(|_| proof.provider == provider);
            made.is_some_and(|made| is_in(Some(&made.id), &made.parts))
        };
        if let Some(proof) = self.proofs.iter().find(proved) {
            return (Whose::Ours, Some(proof.server.clone()));
        }
        let Some(tag) = &seen.tag else {
            return (Whose::SomebodyElse, None);
        };
        let mut records = self.records.sound.iter();
        let record = records.find(|record| record.id == *tag);
        let has_id = record
            .and_then(Record::server)
            .is_some_and(|server| server.provider_id.is_some());
        let is_unread = self.broken.contains(tag) || (record.is_none() && self.records.know(tag));
        let whose = if has_id {
            Whose::CopiedTag
        } else if record.is_some() || is_unread || self.proofs.iter().any(|its| its.server == *tag)
        {
            // Its start may be under way, or its answer was lost.
            Whose::CannotTell
        } else {
            return (Whose::OtherAnyrig, None);
        };
        (whose, Some(tag.clone()))
    }

    /// The account's own region, and each one where this computer ever had a server with that login, because a disk,
    /// a snapshot or an address can outlive its server.
    fn regions(&self, account: &anyrig_config::Account) -> BTreeSet<String> {
        let mut regions: BTreeSet<_> = account.region.iter().cloned().collect();
        for record in &self.records.sound {
            let its = &record.account;
            if (&its.provider, &its.profile) == (&account.provider, &account.profile) {
                regions.extend(record.server().map(|server| server.region.clone()));
            }
        }
        let its = self.proofs.iter();
        let its = its
            .filter(|its| (&its.provider, &its.profile) == (&account.provider, &account.profile));
        regions.extend(its.map(|proof| proof.region.clone()));
        regions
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
            let ask: Ask<Heard<Vec<Seen>>> = Box::new(move || {
                let question = Question {
                    list: "everything",
                    provider: &account.provider,
                    profile: &account.profile,
                    region: &region,
                };
                ask_once(&home, question, || {
                    let provider = providers.of(&account, &home)?;
                    run(within(limit, provider.everything(&region)))
                })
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
        let (mut old, mut heard) = (None, Vec::new());
        for (region, answer) in asked.into_iter().zip(&mut answers) {
            match answer {
                Ok(its) => {
                    regions.push(region.clone());
                    heard.push((region, its));
                }
                Err(why) => {
                    problem.get_or_insert(why);
                    unseen.push(region);
                }
            }
        }
        // An old answer comes last, so what a new one says of the same thing counts.
        heard.sort_by_key(|(_, its)| its.old.is_some());
        for (region, its) in heard {
            old = old.or(its.old);
            for one in its.answer {
                // A provider whose things have no region gives all of them for each one.
                let is_same =
                    |(_, known): &(String, Seen)| (known.thing, &known.id) == (one.thing, &one.id);
                if !seen.iter().any(is_same) {
                    seen.push((region.clone(), one));
                }
            }
        }
        let held = |(region_asked, seen): (String, Seen)| {
            let (whose, server) = known.whose(&account.provider, &seen);
            // Ours goes by the name that the person gave it. The provider only has its ID as a name.
            let is_server = whose == Whose::Ours && seen.thing == Thing::Server;
            let mut ours = known.records.sound.iter();
            let ours = ours.find(|record| is_server && Some(&record.id) == server.as_ref());
            // The record knows where it was started, and the question may have been about another region.
            let region = ours.and_then(Record::server);
            let region = region.map_or(region_asked, |server| server.region.clone());
            let ours = ours.map(|record| record.name.clone());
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
                bytes: seen.bytes,
                price_per_hour: seen.price_per_hour,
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
            old,
        }
    };
    Ok(accounts.into_iter().map(holding).collect())
}
