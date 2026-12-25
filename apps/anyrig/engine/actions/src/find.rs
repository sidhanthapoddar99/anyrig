//! Which servers a name, an ID or some labels mean. A label or a name only finds a server. Whether it may be
//! ended is for its proof to say.

use std::collections::BTreeMap;

use anyrig_base::proof::{Found, Proof, unreadable};
use anyrig_storage::can_keep_disk;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::Record,
};

use crate::{engine::Engine, own};

/// One server that this computer knows of.
#[derive(Clone, Debug)]
pub struct Server {
    pub id: RecordId,
    pub provider: String,
    /// The login that it was started with, by its name in the provider's own config.
    pub profile: String,
    pub name: Option<String>,
    pub open: bool,
    /// Missing when it cannot be read or was lost.
    pub record: Option<Record>,
}

/// Which records to look through. A long history takes a while to read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Among {
    Open,
    All,
}

/// The servers with some labels.
#[derive(Debug, Default)]
pub struct Labelled {
    pub open: Vec<Server>,
    pub past: Vec<Server>,
    /// Open ones whose labels nobody can read, so each of them may be meant too.
    pub unknown: Vec<String>,
}

impl Server {
    fn of_record(record: Record) -> Self {
        Self {
            id: record.id.clone(),
            provider: record.account.provider.clone(),
            profile: record.account.profile.clone(),
            name: Some(record.name.clone()),
            open: record.is_open(),
            record: Some(record),
        }
    }

    fn of_proof(proof: Proof) -> Self {
        Self {
            id: proof.server,
            provider: proof.provider,
            profile: proof.profile,
            name: Some(proof.name),
            open: true,
            record: None,
        }
    }

    /// Its record, which a command on it needs, because only that says whether its end is proved.
    pub fn on_record(self, engine: &Engine) -> Result<Record, Refusal> {
        if let Some(record) = self.record {
            return Ok(record);
        }
        if let Found::Whole(proof) = Proof::read(&engine.home, &self.id)?
            && engine.store.get(&self.id)?.is_none()
        {
            return Err(proof.not_recorded());
        }
        Err(Refusal::new(
            Cause::RecordDamaged,
            format!(
                "The record of server {} cannot be read, so nobody can tell whether it ends by itself",
                self.id
            ),
            format!("End it by its ID: anyrig down {}", self.id),
        ))
    }

    /// Its name with its ID, for a sentence.
    pub fn called(&self) -> String {
        self.name.as_ref().map_or_else(
            || self.id.to_string(),
            |name| format!("{name} ({})", self.id),
        )
    }
}

/// The one server that this name or ID means, for work on it: a rented one, or one of the person's own.
pub fn to_work_on(engine: &Engine, word: &str) -> Result<Server, Refusal> {
    let own = match own::find(engine, word) {
        Ok(own) => own,
        Err(why) => {
            // A rented one with the same name is meant then, because nothing works on the other yet.
            return match open_with_name(engine, word)?.is_empty() {
                true => Err(why),
                false => rented(engine, word),
            };
        }
    };
    let Some(own) = own else {
        return rented(engine, word);
    };
    let is_name = word.parse::<RecordId>().is_err();
    let rented = if is_name {
        open_with_name(engine, word)?
    } else {
        Vec::new()
    };
    if rented.is_empty() {
        return Ok(Server::of_record(own));
    }
    let ids: Vec<_> = rented.iter().map(ToString::to_string).collect();
    Err(Refusal::new(
        Cause::Usage,
        format!(
            "Your own server and a rented one are both called {word}: {} and {}",
            own.id,
            ids.join(", ")
        ),
        "Name the one you mean by its ID",
    ))
}

/// The server whose disk somebody wants to keep. One that has none at a provider is refused before anybody is asked.
pub fn to_keep(engine: &Engine, word: &str) -> Result<Record, Refusal> {
    let record = to_work_on(engine, word)?.on_record(engine)?;
    can_keep_disk(&record)?;
    Ok(record)
}

/// The one rented server that this name or ID means. An ID needs no record: the server's proof is enough. One of
/// the person's own is refused, because whoever asks here may extend or end what it gets.
pub fn one(engine: &Engine, word: &str) -> Result<Server, Refusal> {
    match rented(engine, word) {
        Err(why) if why.cause == Cause::NotFound && own::is_own(engine, word)? => {
            Err(own::neither_starts_nor_ends(word))
        }
        // A rented one from before with the same name. "Gone already" would sound as if the own one were gone.
        Ok(past) if !past.open && own::is_own(engine, word)? => {
            Err(own::neither_starts_nor_ends(word))
        }
        found => found,
    }
}

fn rented(engine: &Engine, word: &str) -> Result<Server, Refusal> {
    match word.parse() {
        Ok(id) => by_id(engine, &id),
        Err(_) => by_name(engine, word),
    }
}

fn by_id(engine: &Engine, id: &RecordId) -> Result<Server, Refusal> {
    match engine.store.get(id)? {
        Some(Row::Sound(record)) if record.server().is_some() => Ok(Server::of_record(*record)),
        Some(Row::Damaged(damaged)) if damaged.may_be_a_server() => Ok(Server {
            id: id.clone(),
            provider: damaged.account.provider,
            profile: damaged.account.profile,
            name: None,
            open: damaged.open,
            record: None,
        }),
        Some(_) => Err(none(&format!("Record {id} is no server"), &[])),
        None => match Proof::read(&engine.home, id)? {
            Found::Whole(proof) => Ok(Server::of_proof(*proof)),
            Found::Unreadable => Err(unreadable(&engine.home, id)),
            Found::Missing => Err(none(&format!("There is no server {id}"), &[])),
        },
    }
}

/// An open server with this name. When none is open, the newest past one, so that ending it again is no
/// error. That one never stands in for an open server whose name nobody can read, because "gone already" would
/// then hide a server that still costs money.
fn by_name(engine: &Engine, name: &str) -> Result<Server, Refusal> {
    let mut open = called(engine, name, Among::Open)?.known;
    if open.len() > 1 {
        let ids: Vec<_> = open.iter().map(|one| one.id.to_string()).collect();
        return Err(Refusal::new(
            Cause::Usage,
            format!(
                "{} open servers are called {name}: {}",
                ids.len(),
                ids.join(", ")
            ),
            "Name the one you mean by its ID",
        ));
    }
    if let Some(server) = open.pop() {
        return Ok(server);
    }
    let all = called(engine, name, Among::All)?;
    let past = all.known.into_iter().max_by(|a, b| a.id.cmp(&b.id));
    past.filter(|_| all.unknown.is_empty())
        .ok_or_else(|| none(&format!("No open server is called {name}"), &all.unknown))
}

fn called(engine: &Engine, name: &str, among: Among) -> Result<All, Refusal> {
    let mut all = all(engine, among)?;
    all.known
        .retain(|server| server.name.as_deref() == Some(name));
    Ok(all)
}

/// The IDs of the open servers with this name.
pub fn open_with_name(engine: &Engine, name: &str) -> Result<Vec<RecordId>, Refusal> {
    let all = called(engine, name, Among::Open)?.known.into_iter();
    Ok(all.map(|server| server.id).collect())
}

/// The servers of this computer that carry every one of these labels.
pub fn labelled(engine: &Engine, labels: &BTreeMap<String, String>) -> Result<Labelled, Refusal> {
    let all = all(engine, Among::All)?;
    let mut found = Labelled {
        unknown: all.unknown,
        ..Labelled::default()
    };
    for server in all.known {
        match &server.record {
            // Its labels were in the database.
            None => found.unknown.push(server.id.to_string()),
            Some(record) if !carries(&record.labels, labels) => {}
            Some(_) if server.open => found.open.push(server),
            Some(_) => found.past.push(server),
        }
    }
    if found.open.is_empty() && found.past.is_empty() && found.unknown.is_empty() {
        let labels: Vec<_> = labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
        return Err(none(
            &format!("No server has {}", labels.join(" and ")),
            &[],
        ));
    }
    Ok(found)
}

/// Whether a server's labels hold every one that was asked for.
pub fn carries(its: &BTreeMap<String, String>, asked: &BTreeMap<String, String>) -> bool {
    asked
        .iter()
        .all(|(name, value)| its.get(name) == Some(value))
}

struct All {
    known: Vec<Server>,
    /// Open ones whose names nobody can read.
    unknown: Vec<String>,
}

/// Every server that this computer owns, from the records and from the proofs that have none.
fn all(engine: &Engine, among: Among) -> Result<All, Refusal> {
    // A start writes its record before its proof, so in this order none of them looks lost.
    let mut proofs = engine.home.proofs()?;
    let records = engine.store.list(among == Among::Open)?;
    proofs.retain(|id| !records.know(id));
    if among == Among::Open {
        // One whose record is closed is no open server.
        let known = proofs.iter().map(|id| engine.store.get(id));
        let known = known.collect::<Result<Vec<_>, _>>()?;
        let mut known = known.into_iter();
        proofs.retain(|_| known.next().flatten().is_none());
    }
    let mut all = All {
        known: Vec::new(),
        unknown: Vec::new(),
    };
    for damaged in records.damaged {
        if damaged.open && damaged.may_be_a_server() {
            all.unknown.push(damaged.id);
        }
    }
    let own = records
        .sound
        .into_iter()
        .filter(|record| record.server().is_some() && record.owner == engine.node);
    all.known.extend(own.map(Server::of_record));
    for id in proofs {
        match Proof::read(&engine.home, &id) {
            Ok(Found::Whole(proof)) => all.known.push(Server::of_proof(*proof)),
            Ok(Found::Missing) => {}
            Ok(Found::Unreadable) | Err(_) => all.unknown.push(id.to_string()),
        }
    }
    Ok(all)
}

fn none(message: &str, unknown: &[String]) -> Refusal {
    let message = if unknown.is_empty() {
        message.to_owned()
    } else {
        format!(
            "{message}. These open servers cannot be read, and one of them may be it: {}",
            unknown.join(", ")
        )
    };
    Refusal::new(
        Cause::NotFound,
        message,
        "See what runs with anyrig ps, and what ran with anyrig history",
    )
}
