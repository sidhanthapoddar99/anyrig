//! Adding an own server, and confirming the host key of one that stands in the file already.
//!
//! The host key is fetched without a login and shown. Only a person who compared it, or a program that names it,
//! goes on. A yes in advance is not enough, because it says nothing about the key.

use std::collections::BTreeMap;

use anyrig_access::{Access, Known, LIMITS, first_look};
use anyrig_base::{random, steps};
use anyrig_config::{Config, OwnServer};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    own::OwnServer as FoundOut,
    record::{Body, RECORD_VERSION, Record},
    words::clean,
};

use super::{account, called, known, listed, way};
use crate::{Engine, find};

/// A server that showed its host key. Nothing is written yet.
#[derive(Clone, Debug)]
pub struct Seen {
    pub name: String,
    pub server: OwnServer,
    /// What it shows now.
    pub shows: Known,
    /// What was confirmed before, when that is another key.
    pub before: Option<Known>,
    /// The record that this goes on with: the server's own, or one that has the same host key.
    record: Option<Record>,
    /// The folder of the first look, when no record has one.
    looked_as: RecordId,
    /// Whether the entry has to be written into the file.
    is_new: bool,
}

/// Fetches the host key of a server that is not in the file yet.
pub async fn look_at_new(engine: &Engine, name: &str, server: OwnServer) -> Result<Seen, Refusal> {
    let config = engine.read_config()?;
    if config.servers.contains_key(name) {
        return Err(Refusal::new(
            Cause::Usage,
            format!("An own server is called {name} already"),
            format!(
                "Choose another name. To confirm the host key of that one: anyrig server confirm {name}"
            ),
        ));
    }
    if let Some(id) = find::open_with_name(engine, name)?.first() {
        return Err(Refusal::new(
            Cause::Usage,
            format!("A rented server is called {name} already: {id}"),
            "Choose another name, so that a command cannot mean both",
        ));
    }
    // Everything that is wrong with the entry is said before anything is asked.
    config.with_server(name, &server, &engine.home.config(), engine.names())?;
    let seen = look(engine, name, server, None).await?;
    let found = has_key(engine, &seen.shows, None)?;
    let its_id = found.as_ref().map(|its| &its.id);
    let refused = match &found {
        Some(other) if config.servers.contains_key(&other.name) => Some(same_as(other)),
        _ => called(engine, name)?
            .filter(|its| Some(&its.id) != its_id)
            .map(|its| name_is_taken(&its)),
    };
    if let Some(why) = refused {
        discard(engine, &seen).await?;
        return Err(why);
    }
    // One that is found here has lost its entry, or it was never written. It goes on under the new name.
    Ok(Seen {
        is_new: true,
        record: found,
        ..seen
    })
}

/// Fetches the host key of a server that stands in the file.
pub async fn look_again(engine: &Engine, name: &str) -> Result<Seen, Refusal> {
    let server = listed(engine, name)?;
    let record = called(engine, name)?;
    let seen = look(engine, name, server, record).await?;
    let its_id = seen.record.as_ref().map(|record| &record.id);
    let Some(other) = has_key(engine, &seen.shows, its_id)? else {
        return Ok(seen);
    };
    let is_left = !engine.read_config()?.servers.contains_key(&other.name);
    if is_left && seen.record.is_none() {
        // The person gave it another name in the file.
        return Ok(Seen {
            record: Some(other),
            ..seen
        });
    }
    discard(engine, &seen).await?;
    Err(same_as(&other))
}

async fn look(
    engine: &Engine,
    name: &str,
    server: OwnServer,
    record: Option<Record>,
) -> Result<Seen, Refusal> {
    let looked_as = match &record {
        Some(record) => record.id.clone(),
        None => random::record_id(engine.now())?,
    };
    let before = record.as_ref().and_then(super::known_key);
    let way = way(engine, name, &server, looked_as.clone(), before.clone())?;
    let shows = match first_look(&engine.home, &way, LIMITS).await {
        Ok(shows) => shows,
        Err(why) => {
            if record.is_none() {
                Access::to_own(&engine.home, &way, LIMITS).forget().await?;
            }
            return Err(why);
        }
    };
    steps::reached("own.looked");
    Ok(Seen {
        name: name.to_owned(),
        server,
        before: before.filter(|before| before.key != shows.key),
        shows,
        record,
        looked_as,
        is_new: false,
    })
}

/// The own server that has this host key already, but for the one with this ID.
fn has_key(
    engine: &Engine,
    shows: &Known,
    but: Option<&RecordId>,
) -> Result<Option<Record>, Refusal> {
    let mut all = known(engine)?.into_iter();
    Ok(all.find(|record| {
        Some(&record.id) != but
            && record
                .own_server()
                .is_some_and(|own| own.host_key == shows.key)
    }))
}

fn same_as(other: &Record) -> Refusal {
    let name = clean(&other.name);
    Refusal::new(
        Cause::Usage,
        format!("That server is in anyrig already, as {name}: it shows the same host key"),
        "Use it under that name. When they are two machines, such as copies of one image, give one of them a new \
         host key: ssh-keygen -A after its old ones are removed",
    )
}

/// The refusal for a name that a record without an entry still has. Its host key is another one, so nobody can
/// tell here whether it is the same machine with a new system.
fn name_is_taken(other: &Record) -> Refusal {
    let name = clean(&other.name);
    Refusal::new(
        Cause::Usage,
        format!(
            "anyrig still knows a server as {name} that shows another host key, and config.toml names it no more"
        ),
        format!(
            "When it has a new system or is gone, take the old one out: anyrig server forget {name}. Then add it \
             again. Otherwise choose another name"
        ),
    )
}

/// Removes what the first look left, when nobody goes on with it.
pub async fn discard(engine: &Engine, seen: &Seen) -> Result<(), Refusal> {
    let is_its_own = seen.record.as_ref().map(|record| &record.id) == Some(&seen.looked_as);
    if is_its_own {
        return Ok(());
    }
    Access::new(&engine.home, &seen.looked_as, LIMITS)
        .forget()
        .await
}

impl Seen {
    #[cfg(test)]
    pub(super) fn for_tests(name: &str, server: OwnServer, fingerprint: &str) -> Self {
        Self {
            name: name.to_owned(),
            server,
            shows: Known {
                key: "ssh-ed25519 BBBB".to_owned(),
                fingerprint: fingerprint.to_owned(),
            },
            before: None,
            record: None,
            looked_as: RecordId::from_parts(2, [2; 10]),
            is_new: false,
        }
    }

    /// Whether the host key is the one that was confirmed before.
    pub fn is_confirmed(&self) -> bool {
        let its = self.record.as_ref().and_then(Record::own_server);
        !self.is_new && its.is_some_and(|own| own.host_key == self.shows.key && !self.is_renamed())
    }

    fn is_renamed(&self) -> bool {
        let record = self.record.as_ref();
        record.is_some_and(|record| record.name != self.name)
    }

    /// Whether a program named the key that the server shows. `given` is the fingerprint, as it was printed.
    pub fn is_as_given(&self, given: Option<&str>) -> Result<(), Refusal> {
        let (name, shows) = (clean(&self.name), &self.shows.fingerprint);
        match given {
            Some(given) if given.trim() == shows => Ok(()),
            Some(given) => Err(Refusal::new(
                Cause::HostKey,
                format!(
                    "{name} shows the host key {shows}, and not the one that was given: {}",
                    clean(given)
                ),
                "Compare it on the server itself: ssh-keygen -l -f /etc/ssh/ssh_host_ed25519_key.pub",
            )),
            None => Err(Refusal::new(
                Cause::NotConfirmed,
                format!("{name} shows the host key {shows}, and nobody has confirmed it"),
                format!(
                    "Compare it on the server itself: ssh-keygen -l -f /etc/ssh/ssh_host_ed25519_key.pub. When \
                     it is the same, add --host-key {shows}"
                ),
            )),
        }
    }
}

/// Writes down a server whose host key somebody confirmed: first the record, then the entry in the file. A crash
/// in between leaves a record that the same command goes on with.
pub async fn keep(engine: &mut Engine, seen: Seen) -> Result<Record, Refusal> {
    discard(engine, &seen).await?;
    let now = engine.now();
    let mut found = FoundOut {
        host_key: seen.shows.key.clone(),
        fingerprint: seen.shows.fingerprint.clone(),
        confirmed_at: now,
        asked: None,
        checked: None,
        forgotten_at: None,
    };
    let mut record = match &seen.record {
        Some(record) => record.clone(),
        None => Record {
            version: RECORD_VERSION,
            id: seen.looked_as.clone(),
            owner: engine.node.clone(),
            requester: engine.node.clone(),
            name: String::new(),
            description: String::new(),
            project: None,
            account: account(engine, &seen.name),
            labels: BTreeMap::new(),
            created_at: now,
            changed_at: now,
            body: Body::OwnServer(found.clone()),
        },
    };
    if let Some(own) = record
        .own_server()
        .filter(|own| own.host_key == found.host_key)
    {
        // The same machine, so what it said about itself still counts.
        (found.asked, found.checked) = (own.asked.clone(), own.checked.clone());
    }
    record.name.clone_from(&seen.name);
    record.account = account(engine, &seen.name);
    record.changed_at = now;
    record.body = Body::OwnServer(found);
    engine.store.write(|write| {
        // Looked at again inside the change, because two programs may add the same server at once.
        for other in write.list(true)?.sound {
            let Some(own) = other.own_server() else {
                continue;
            };
            if other.owner != record.owner || other.id == record.id {
                continue;
            }
            if own.host_key == seen.shows.key {
                return Err(same_as(&other));
            }
            if other.name == record.name {
                return Err(name_is_taken(&other));
            }
        }
        write.put(&record)
    })?;
    steps::reached("own.recorded");
    if seen.is_new {
        engine.config = Config::add_server(&engine.home, engine.names(), &seen.name, &seen.server)?;
        steps::reached("own.entered");
    }
    Ok(record)
}
