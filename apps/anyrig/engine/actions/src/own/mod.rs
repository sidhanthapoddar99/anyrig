//! The person's own servers, which anyrig neither starts nor ends: adding one by its address and its host key,
//! asking how it is, stopping what was left running there, and taking it out again.
//!
//! config.toml holds what the person writes, and a record holds what anyrig found out. The two belong together by
//! the name, and the host key says which machine it is.

pub mod add;
pub mod check;
pub mod forget;
pub mod stop;

use std::path::PathBuf;

use anyrig_access::{Entry, Known, Login, Own, not_confirmed};
use anyrig_config::{Config, OwnServer};
use anyrig_provider_contract::Address;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    money::Usd,
    own::OWN,
    record::Record,
    words::clean,
};

use crate::Engine;

/// The refusal for whatever would start, extend or end one of the person's own servers.
pub fn neither_starts_nor_ends(name: &str) -> Refusal {
    let name = clean(name);
    Refusal::new(
        Cause::Unsupported,
        format!("{name} is your own server, and anyrig neither starts nor ends your own server"),
        format!(
            "End a command on it: anyrig stop --all-on {name}. Take it out of anyrig: anyrig server forget \
             {name}"
        ),
    )
}

/// The refusal for whoever names an own server where an account is wanted, as for a new server or a list of types.
pub(crate) fn is_no_account(name: &str) -> Refusal {
    let name = clean(name);
    Refusal::new(
        Cause::Unsupported,
        format!("{name} is your own server and no account, so nothing can be started with it"),
        format!("Work on it as it is: anyrig exec {name} -- <command>"),
    )
}

/// The own servers that this computer knows, each by its record.
pub(crate) fn known(engine: &Engine) -> Result<Vec<Record>, Refusal> {
    let open = engine.store.list(true)?.sound.into_iter();
    Ok(open
        .filter(|record| record.own_server().is_some() && record.owner == engine.node)
        .collect())
}

/// The one with this name. No two have the same one.
pub(crate) fn called(engine: &Engine, name: &str) -> Result<Option<Record>, Refusal> {
    let mut known = known(engine)?.into_iter();
    Ok(known.find(|record| record.name == name))
}

/// The entry with this name in the file. The engine may have been opened without the file, because an error in it
/// keeps nobody away from a rented server. Here that error is the answer.
pub(crate) fn listed(engine: &Engine, name: &str) -> Result<OwnServer, Refusal> {
    if let Some(server) = engine.config.servers.get(name) {
        return Ok(server.clone());
    }
    let config = engine.read_config()?;
    let server = config.servers.get(name).cloned();
    server.ok_or_else(|| {
        let name = clean(name);
        Refusal::new(
            Cause::NotFound,
            format!("config.toml names no own server {name}"),
            format!(
                "Write it there again under [servers.{name}]. Or take it out of anyrig: anyrig server forget \
                 {name}"
            ),
        )
    })
}

/// What work on this own server needs, or why nobody may work on it.
pub(crate) fn entry(engine: &Engine, record: &Record) -> Result<Entry, Refusal> {
    let server = listed(engine, &record.name)?;
    let way = way(
        engine,
        &record.name,
        &server,
        record.id.clone(),
        known_key(record),
    )?;
    Ok(Entry {
        way,
        folder: server.work_folder().to_owned(),
        price_per_hour: server.usd_per_hour.unwrap_or(Usd::ZERO),
    })
}

fn known_key(record: &Record) -> Option<Known> {
    let own = record.own_server()?;
    Some(Known {
        key: own.host_key.clone(),
        fingerprint: own.fingerprint.clone(),
    })
}

/// The way to a server, through the one in between when there is one. That one has to be confirmed itself.
pub(crate) fn way(
    engine: &Engine,
    name: &str,
    server: &OwnServer,
    alias: RecordId,
    known: Option<Known>,
) -> Result<Own, Refusal> {
    let via = match &server.via {
        None => None,
        Some(via) => {
            let its = listed(engine, via)?;
            let record = called(engine, via)?.ok_or_else(|| not_confirmed(via))?;
            Some(Box::new(direct(
                via,
                &its,
                record.id.clone(),
                known_key(&record),
            )?))
        }
    };
    Ok(Own {
        via,
        ..direct(name, server, alias, known)?
    })
}

fn direct(
    name: &str,
    server: &OwnServer,
    alias: RecordId,
    known: Option<Known>,
) -> Result<Own, Refusal> {
    let wrong = |field: &str, what: String| {
        Refusal::new(
            Cause::Config,
            format!("`servers.{name}.{field}` in config.toml {what}"),
            "Correct it, then try again",
        )
    };
    let reached = server.reached().map_err(|what| wrong("ssh", what))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let key = server.key_path(home).map_err(|what| wrong("key", what))?;
    Ok(Own {
        name: name.to_owned(),
        alias,
        address: Address {
            host: reached.host,
            port: reached.port,
            user: reached.user,
        },
        login: key.map_or(Login::Agent, Login::Key),
        known,
        via: None,
        tunnel: server.tunnel.clone(),
    })
}

/// The one that this name or ID means, for work on it. Nothing when it means none of the person's own servers.
pub(crate) fn find(engine: &Engine, word: &str) -> Result<Option<Record>, Refusal> {
    if let Ok(id) = word.parse::<RecordId>() {
        let all = engine.store.get(&id)?;
        return Ok(match all {
            Some(anyrig_store::Row::Sound(record)) if record.own_server().is_some() => {
                Some(*record)
            }
            _ => None,
        });
    }
    if let Some(record) = called(engine, word)? {
        return Ok(Some(record));
    }
    if engine.config.servers.contains_key(word) {
        return Err(not_confirmed(word));
    }
    Ok(None)
}

/// Whether a word names an own server, confirmed or not.
pub(crate) fn is_own(engine: &Engine, word: &str) -> Result<bool, Refusal> {
    match find(engine, word) {
        Ok(found) => Ok(found.is_some()),
        Err(why) if why.cause == Cause::NotConfirmed => Ok(true),
        Err(why) => Err(why),
    }
}

/// The account of its record: no provider, the name that the person gave it, and this computer.
pub(crate) fn account(engine: &Engine, name: &str) -> anyrig_types::server::Account {
    anyrig_types::server::Account {
        provider: OWN.to_owned(),
        profile: name.to_owned(),
        account_id: engine.node.to_string(),
    }
}

impl Engine {
    /// The file as it is now. An error in it is an error here.
    pub(crate) fn read_config(&self) -> Result<Config, Refusal> {
        Config::read(&self.home.config(), self.names())
    }
}

#[cfg(test)]
mod tests;
