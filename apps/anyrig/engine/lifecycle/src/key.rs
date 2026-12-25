//! The key of a request. Asking again with it gives the same server back, so a program that lost the
//! answer, or crashed and tries again, never pays for two.

use std::time::{Duration, Instant};

use anyrig_base::lock::Lock;
use anyrig_store::{Records, Row};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    record::Record,
    server::{Capacity, Group, RequestKey, ServerState},
};

use crate::{Lifecycle, not_a_server, server_mut};

/// A key is a short word that a program makes up, and not a place to keep something.
const LONGEST: usize = 200;

/// Refuses a key that could be a mistake. An empty one is most likely a variable that was never set, and
/// then every request of that program would be the same one.
pub(crate) fn check(key: &str) -> Result<(), Refusal> {
    let wrong = if key.trim().is_empty() {
        "is empty"
    } else if key.len() > LONGEST {
        "is too long"
    } else if key.chars().any(char::is_control) {
        "holds a character that nobody can see"
    } else {
        return Ok(());
    };
    Err(Refusal::new(
        Cause::Usage,
        format!("The request key {wrong}"),
        format!("Give a key of 1 to {LONGEST} letters that is new for each server you want"),
    ))
}

fn key_of(record: &Record) -> Option<&RequestKey> {
    record.server()?.request.as_ref()
}

fn group_of(record: &Record) -> Option<&Group> {
    record.server()?.group.as_ref()
}

/// The open servers that the same requester asked for with the same key: one, or those of a group. A closed
/// one frees its key, because a program that starts again after its server ended needs a new server. An open
/// record that cannot be read may hold the key too, and then the caps refuse the start.
pub(crate) fn holders<'a>(records: &'a Records, requester: &NodeId, key: &str) -> Vec<&'a Record> {
    let has_it = |one: &&Record| {
        one.is_open()
            && one.requester == *requester
            && key_of(one).is_some_and(|its| its.key == key)
    };
    let mut holders: Vec<_> = records.sound.iter().filter(has_it).collect();
    holders.sort_by_key(|one| group_of(one).map(|group| group.number));
    holders
}

/// The same for a request that is written down as this record, which may have no key.
pub(crate) fn holders_of<'a>(records: &'a Records, wanted: &Record) -> Vec<&'a Record> {
    key_of(wanted).map_or_else(Vec::new, |its| {
        holders(records, &wanted.requester, &its.key)
    })
}

/// How the open server with this key is paid for, when there is one.
pub(crate) fn capacity(records: &Records, requester: &NodeId, key: &str) -> Option<Capacity> {
    let first = holders(records, requester, key);
    first.first()?.server().map(|server| server.capacity)
}

/// Refuses when the first request with this key asked for something else.
///
/// What counts is what the work gets and what is paid for: the account, the type, the region, the capacity,
/// the time and the number of servers. The project and the labels count too, because a program finds and ends its servers by
/// them, and would never see one that carries others. The name and the description are words for people,
/// and a program may word them anew each time. The most it may cost is no part of the request but a limit
/// on starting, and a repeat starts nothing. So is the number of servers that will do.
pub(crate) fn same_request(first: &Record, wanted: &Record) -> Result<(), Refusal> {
    let other: Vec<_> = asked_for(first)
        .into_iter()
        .zip(asked_for(wanted))
        .filter(|(was, is)| was != is)
        .map(|((what, was), (_, is))| format!("{what} was {was} and is {is} now"))
        .collect();
    if other.is_empty() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::KeyTaken,
        format!(
            "This request key belongs to server {}, which was asked for differently: {}",
            first.id,
            other.join(", ")
        ),
        "Give another key for another server, or ask for the same again",
    ))
}

/// What has to be the same, each as a word and its value. The quotes keep a project called "none" apart from
/// no project, and one label with a comma apart from two.
fn asked_for(record: &Record) -> Vec<(&'static str, String)> {
    let account = &record.account;
    let project = record.project.as_ref();
    let group = group_of(record);
    let mut labels = record.labels.clone();
    // The one that anyrig itself makes from the group's name is no more part of the request than the name is.
    if labels.get(Group::LABEL) == group.map(|group| &group.name) {
        labels.remove(Group::LABEL);
    }
    let servers = group.map_or_else(|| "one alone".to_owned(), |group| group.asked.to_string());
    let mut all = vec![
        ("provider", format!("{:?}", account.provider)),
        ("profile", format!("{:?}", account.profile)),
        ("account", format!("{:?}", account.account_id)),
        (
            "project",
            project.map_or_else(|| "none".to_owned(), |project| format!("{project:?}")),
        ),
        ("labels", format!("{labels:?}")),
        ("number of servers", servers),
    ];
    if let Some(server) = record.server() {
        let capacity = match server.capacity {
            Capacity::OnDemand => "on-demand",
            Capacity::Spot => "spot",
        };
        all.push(("type", format!("{:?}", server.server_type)));
        all.push(("region", format!("{:?}", server.region)));
        all.push(("capacity", capacity.to_owned()));
        // Money is set aside for it, so a repeat with more would send what nobody paid attention to.
        let traffic = server.beside.traffic_gib;
        let traffic = traffic.map_or_else(|| "not said".to_owned(), |gib| format!("{gib} GiB"));
        all.push(("traffic", traffic));
        let from = server.from.as_ref();
        let from = from.map_or_else(|| "none".to_owned(), ToString::to_string);
        all.push(("image", from));
    }
    if let Some(key) = key_of(record) {
        all.push(("time", format!("{:#}", key.time)));
    }
    all
}

impl Lifecycle<'_> {
    /// The servers that have the key already, once they are known to be of use. `None` when all of them are gone
    /// by now, so the key is free again. Fewer than `at_least` are refused, because the rest of a group that was
    /// asked for before never comes back.
    pub(crate) async fn first_servers(
        &self,
        ids: &[RecordId],
        at_least: usize,
        most: Duration,
    ) -> Result<Option<Vec<Record>>, Refusal> {
        let began = Instant::now();
        let (mut servers, mut why) = (Vec::new(), None);
        for id in ids {
            let left = most.saturating_sub(began.elapsed());
            match self.first_server(id, left).await {
                Ok(Some(server)) => servers.push(server),
                Ok(None) => {}
                // One of them that is of no use leaves the others as they are.
                Err(its) if its.cause == Cause::NotHealthy => why = why.or(Some(its)),
                Err(its) => return Err(its),
            }
        }
        if servers.len() >= at_least {
            return Ok(Some(servers));
        }
        match (servers.first(), why) {
            (None, None) => Ok(None),
            (None, Some(why)) => Err(why),
            (Some(first), why) => {
                let why = why.map_or_else(String::new, |why| format!(". {}", why.message));
                Err(Refusal::new(
                    Cause::NotHealthy,
                    format!(
                        "Only {} of the servers with this request key still run, and at least {at_least} were \
                         asked for{why}. Nothing was started",
                        servers.len()
                    ),
                    format!(
                        "End those that are left, then ask again with the same key: anyrig down {}",
                        first.id
                    ),
                ))
            }
        }
    }

    /// The server that has the key already, once it is known to be of use. `None` when it is gone by now, so
    /// the key is free again. While a program is at work on it, this waits, but not longer than `most`.
    async fn first_server(&self, id: &RecordId, most: Duration) -> Result<Option<Record>, Refusal> {
        let Some(_lock) = Lock::wait_for(&self.home.lock(id.as_str()), most).await? else {
            return Err(Refusal::new(
                Cause::Busy,
                format!(
                    "Another anyrig is still at work on server {id}, which has this request key"
                ),
                "Wait for it to finish, then ask again with the same key",
            ));
        };
        // Read again under the lock: whoever held it has changed it.
        let mut record = match self.store.get(id)? {
            Some(Row::Sound(record)) => *record,
            Some(Row::Damaged(damaged)) => {
                return Err(Refusal::new(
                    Cause::RecordDamaged,
                    format!("Record {id} cannot be read: {}", damaged.why),
                    format!("End its server first: anyrig down {id}"),
                ));
            }
            None => return Err(not_a_server(id)),
        };
        let server = server_mut(&mut record)?;
        let why = match (server.state, server.provider_id.clone()) {
            (ServerState::Gone, _) => return Ok(None),
            (ServerState::Proved, Some(provider_id)) => {
                let (parts, end) = (server.parts.clone(), server.proved_end);
                if self.is_gone(id, &provider_id, &parts).await? {
                    let how = self.how_it_ended(server, &provider_id).await;
                    let gone_at = self.latest_end(&mut record)?;
                    server_mut(&mut record)?.taking.ended_how = Some(how);
                    self.close(&mut record, gone_at, None).await?;
                    return Ok(None);
                }
                if end.is_none_or(|end| end <= self.clock.now()) {
                    "is past its end and not gone yet"
                } else {
                    let machine = self.provider.look(&provider_id).await?;
                    if machine.is_some_and(|machine| machine.tag.as_ref() == Some(id)) {
                        return Ok(Some(record));
                    }
                    "no longer runs, and something of it is left"
                }
            }
            (ServerState::Wanted, _) => "was asked for, and nobody knows yet whether it did start",
            (ServerState::Ending, _) => "is being ended",
            (ServerState::Pending | ServerState::Proved, _) => {
                "never proved that it ends by itself"
            }
        };
        Err(Refusal::new(
            Cause::NotHealthy,
            format!("Server {id} has this request key, and it {why}. Nothing was started"),
            format!(
                "End it, or wait until it is gone, then ask again with the same key: anyrig down {id}"
            ),
        ))
    }
}
