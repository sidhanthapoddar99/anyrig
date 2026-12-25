//! Taking an own server out of anyrig. Nothing on it changes by that: no folder, no process and no key.

use anyrig_access::{Access, KeptFolder, LIMITS, settle_copies};
use anyrig_base::steps;
use anyrig_config::Config;
use anyrig_store::Row;
use anyrig_types::{
    cause::{Cause, Refusal},
    id::RecordId,
    record::{Body, Record},
    words::clean,
};

use super::{called, find};
use crate::Engine;

/// What would be forgotten, for the question before it.
#[derive(Clone, Debug)]
pub struct Forgetting {
    /// Its name. For a record that nobody can read it is the ID.
    pub name: String,
    /// Where it answers. Nothing when config.toml names it no more.
    pub ssh: Option<String>,
    /// Nothing for an entry that nobody has confirmed.
    pub record: Option<Record>,
    /// A record that nobody can read. Only that one goes, because the entry in config.toml may belong to another
    /// by now.
    pub damaged: Option<RecordId>,
    /// The folders of anyrig that stay on it. Nothing when the server could not be asked.
    pub folders: Option<Vec<String>>,
    /// Commands that nobody follows any more may still run there, and the person knows it.
    pub leaves_runs: bool,
}

/// Finds the server by its name or its ID, and refuses while something of anyrig is at work on it. With
/// `leaves_runs` a command that nobody follows any more is no reason to stay.
pub async fn plan(engine: &Engine, word: &str, leaves_runs: bool) -> Result<Forgetting, Refusal> {
    let config = engine.read_config()?;
    if let Ok(id) = word.parse::<RecordId>()
        && let Some(Row::Damaged(damaged)) = engine.store.get(&id)?
        && damaged.open
        && damaged.is_an_own_server()
        && damaged.owner == engine.node.as_str()
    {
        settle_copies(&engine.home, &engine.store, &engine.node, engine.now())?;
        is_idle(engine, &id, leaves_runs)?;
        let listed = config.servers.get(&damaged.account.profile);
        return Ok(Forgetting {
            name: id.to_string(),
            ssh: listed.map(|server| server.ssh.clone()),
            record: None,
            damaged: Some(id),
            folders: None,
            leaves_runs,
        });
    }
    let record = match find(engine, word) {
        Ok(record) => record,
        // An entry without a confirmed host key has no record, and only the entry goes.
        Err(why) if why.cause == Cause::NotConfirmed => None,
        Err(why) => return Err(why),
    };
    let name = record
        .as_ref()
        .map_or(word, |record| &record.name)
        .to_owned();
    let listed = config.servers.get(&name);
    let is_known = record.as_ref().is_some_and(Record::is_open);
    // An entry with the name of a server that was forgotten before belongs to another one by now.
    if !is_known && (record.is_some() || listed.is_none()) {
        return Err(Refusal::new(
            Cause::NotFound,
            format!("There is no own server {}", clean(word)),
            "See them: anyrig server list",
        ));
    }
    let through: Vec<_> = config
        .servers
        .iter()
        .filter(|(_, server)| server.via.as_ref() == Some(&name))
        .map(|(name, _)| name.as_str())
        .collect();
    if !through.is_empty() {
        return Err(Refusal::new(
            Cause::Busy,
            format!("{} is reached through {}", through.join(", "), clean(&name)),
            "Change `via` of that one in config.toml first, or forget it too",
        ));
    }
    let mut folders = None;
    if let Some(record) = &record {
        let host = engine.host(record);
        host.settle_runs()?;
        settle_copies(&engine.home, &engine.store, &engine.node, engine.now())?;
        is_idle(engine, &record.id, leaves_runs)?;
        if listed.is_some() {
            folders = host.folders(&[]).await.ok().map(|all| {
                let ours = all
                    .into_iter()
                    .filter(|folder| folder.stays != Some(KeptFolder::Gone));
                ours.map(|folder| folder.path).collect()
            });
        }
    }
    Ok(Forgetting {
        ssh: listed.map(|server| server.ssh.clone()),
        name,
        record,
        damaged: None,
        folders,
        leaves_runs,
    })
}

/// Refuses while a run or a copy is open there.
fn is_idle(engine: &Engine, id: &RecordId, leaves_runs: bool) -> Result<(), Refusal> {
    let open = engine.store.list(true)?.sound;
    let at_work: Vec<_> = open
        .iter()
        .filter(|record| match &record.body {
            Body::Run(run) => run.server == *id && !(leaves_runs && run.lost_at.is_some()),
            Body::Copy(copy) => copy.server == *id,
            _ => false,
        })
        .map(|record| format!("{} ({})", clean(&record.name), record.id))
        .collect();
    if at_work.is_empty() {
        return Ok(());
    }
    Err(Refusal::new(
        Cause::Busy,
        format!("This is still open on it: {}", at_work.join(", ")),
        "End a command with anyrig stop <run ID>, or see whether it still runs: anyrig server check. Wait for a \
         copy. When the server never answers again, add --leave-runs",
    ))
}

/// Forgets it: first the entry, then the folder with its host key here, then the record. The record goes last,
/// because the next call finds what is left by it when this one breaks off.
pub async fn forget(engine: &mut Engine, forgetting: &Forgetting) -> Result<(), Refusal> {
    if let Some(id) = &forgetting.damaged {
        is_idle(engine, id, forgetting.leaves_runs)?;
        Access::new(&engine.home, id, LIMITS).forget().await?;
        let now = engine.now();
        return engine.store.write(|write| write.close_damaged(id, now));
    }
    if let Some(record) = &forgetting.record {
        // Again, because something may have begun while the question stood there.
        is_idle(engine, &record.id, forgetting.leaves_runs)?;
    }
    engine.config = Config::remove_server(&engine.home, engine.names(), &forgetting.name)?;
    steps::reached("own.forget.entry");
    let Some(record) = &forgetting.record else {
        return Ok(());
    };
    if forgetting.leaves_runs {
        engine.host(record).leave_lost_runs()?;
    }
    Access::new(&engine.home, &record.id, LIMITS)
        .forget()
        .await?;
    steps::reached("own.forget.folder");
    let now = engine.now();
    let current = called(engine, &record.name)?;
    if let Some(mut record) = current.filter(|its| its.id == record.id) {
        if let Body::OwnServer(own) = &mut record.body {
            own.forgotten_at = Some(now);
        }
        record.changed_at = now;
        engine.store.write(|write| write.put(&record))?;
    }
    steps::reached("own.forget.record");
    Ok(())
}
