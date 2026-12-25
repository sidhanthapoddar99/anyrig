//! Making a bucket or a snapshot, and moving a date: what it would do and cost, and what came of it.

mod shown;

use anyrig_config::Config;
use anyrig_provider_contract::{Provider, Thing};
use anyrig_storage::{Ask, Keeping, Outcome, Recovered, by_default, can_keep_disk};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::{GIB, UseFor, What},
    money::Usd,
    record::Record,
    server::Capacity,
};
use jiff::Timestamp;

pub use shown::Kept;

use super::{find::Found, given::Until};
use crate::{Engine, Settled, given, project, start::Wanted};

/// What a bucket counts as when nobody says how much will lie in it.
pub const BUCKET_COUNTS_AS: u64 = 10 * GIB;

/// A bucket, as far as somebody said it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WantedBucket {
    pub name: String,
    pub account: Option<String>,
    pub region: Option<String>,
    pub use_for: UseFor,
    pub most: Option<u64>,
    pub until: Option<Until>,
    pub project: Option<String>,
    pub labels: Vec<(String, String)>,
}

/// A snapshot of a server's disk, as far as somebody said it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WantedSnapshot {
    pub name: Option<String>,
    pub most: Option<u64>,
    pub until: Option<Until>,
}

impl WantedBucket {
    /// The account's name, and what is asked for.
    pub fn ask(&self, engine: &Engine) -> Result<(String, Ask<'static>), Refusal> {
        let config = &engine.config;
        let (account, region) = place(config, self.account.clone(), self.region.clone())?;
        let now = engine.now();
        let delete_on = match self.until {
            Some(until) => until.moment(now)?,
            None => by_default(What::Bucket, Some(self.use_for), config, now),
        };
        let ask = Ask {
            what: What::Bucket,
            name: self.name.clone(),
            project: project::name(config, self.project.as_ref()).map_err(|wrong| wrong.refusal)?,
            labels: project::labels(config, given::labels(&self.labels)?)
                .map_err(|wrong| wrong.refusal)?,
            profile: config.accounts[&account].profile.clone(),
            region,
            server: None,
            use_for: Some(self.use_for),
            delete_on,
            most_bytes: self.most.unwrap_or(BUCKET_COUNTS_AS),
            arch: None,
            built: None,
        };
        Ok((account, ask))
    }
}

/// The account that pays and the region, by the rules of a start.
pub(crate) fn place(
    config: &Config,
    account: Option<String>,
    region: Option<String>,
) -> Result<(String, String), Refusal> {
    let wanted = Wanted {
        account,
        server_type: None,
        region,
        capacity: Capacity::OnDemand,
        time: None,
        traffic_out_gib: None,
        max_usd: None,
        key: None,
        name: None,
        description: None,
        project: None,
        labels: Vec::new(),
        size: None,
        from: None,
    };
    wanted.place(config).map_err(|wrong| wrong.refusal)
}

impl WantedSnapshot {
    /// What is asked for, of the disk of this server.
    pub async fn ask<'a>(
        &self,
        engine: &Engine,
        provider: &dyn Provider,
        server: &'a Record,
    ) -> Result<Ask<'a>, Refusal> {
        can_keep_disk(server)?;
        let now = engine.now();
        let delete_on = match self.until {
            Some(until) => until.moment(now)?,
            None => by_default(What::Snapshot, None, &engine.config, now),
        };
        Ok(Ask {
            what: What::Snapshot,
            name: self.name.clone().unwrap_or_else(|| {
                let day = engine.times().day(now);
                format!("{}, {day}", server.name)
            }),
            ..of_disk(provider, server, self.most, delete_on).await?
        })
    }
}

/// What the disk of a server asks for: its whole size, until the provider names a smaller one, and its processor.
///
/// `most` is what a person says of the size. It counts only where the provider says nothing: a later server gets a disk
/// of this size, and on one that is smaller than the copy it would not start.
pub(crate) async fn of_disk<'a>(
    provider: &dyn Provider,
    server: &'a Record,
    most: Option<u64>,
    delete_on: Timestamp,
) -> Result<Ask<'a>, Refusal> {
    let its = server
        .server()
        .ok_or_else(|| Refusal::internal(format!("Record {} is no server", server.id)))?;
    let known = disk(provider, server, &its.region, &its.parts).await?;
    let most_bytes = known.or(most).ok_or_else(|| {
        Refusal::new(
            Cause::CannotTell,
            format!(
                "The provider does not say how large the disk of {} is",
                server.name
            ),
            "Say the most that it can be, such as --most 30G",
        )
    })?;
    let offers = provider.offers(&its.region).await?;
    let offer = offers
        .into_iter()
        .find(|offer| offer.server_type == its.server_type);
    let arch = offer.and_then(|offer| offer.specs.arch);
    Ok(Ask {
        what: What::Snapshot,
        name: String::new(),
        project: server.project.clone(),
        labels: server.labels.clone(),
        profile: server.account.profile.clone(),
        region: its.region.clone(),
        server: Some(server),
        use_for: None,
        delete_on,
        most_bytes,
        arch: arch.map(|arch| arch.word().to_owned()),
        built: None,
    })
}

/// The size of the server's own disks, as the provider shows them. Without one nobody knows what the copy can cost.
async fn disk(
    provider: &dyn Provider,
    server: &Record,
    region: &str,
    parts: &[String],
) -> Result<Option<u64>, Refusal> {
    let all = provider.everything(region).await?;
    let disks = all
        .iter()
        .filter(|one| one.thing == Thing::Disk && parts.contains(&one.id));
    let sizes: Option<Vec<_>> = disks.map(|one| one.bytes).collect();
    let sum = sizes.map_or(0, |all| all.iter().sum::<u64>());
    if sum > 0 {
        return Ok(Some(sum));
    }
    // Some providers show no disk while a server holds it, and say the size with the server.
    let id = server.server().and_then(|its| its.provider_id.as_ref());
    let its = all
        .iter()
        .find(|one| one.thing == Thing::Server && Some(&one.id) == id);
    Ok(its.and_then(|one| one.bytes).filter(|size| *size > 0))
}

/// The date that somebody names for a thing that is there. It counts from now.
pub async fn keep(engine: &Engine, found: &Found, until: Until) -> Result<Kept, Refusal> {
    keep_to(engine, found, until.moment(engine.now())?).await
}

/// The same for a date that a person has seen already.
pub(crate) async fn keep_to(
    engine: &Engine,
    found: &Found,
    date: Timestamp,
) -> Result<Kept, Refusal> {
    let provider = engine.provider(&found.provider, &found.profile)?;
    let keeping = engine.keeping(&*provider);
    let (record, note) = keeping.keep_until(&found.id, date).await?;
    let note = note.map(|why| Recovered {
        id: record.id.to_string(),
        what: record.kept().map(|kept| kept.what),
        name: Some(record.name.clone()),
        outcome: Outcome::Noted(why),
    });
    let settled = note.and_then(super::settled).into_iter().collect();
    Kept::done(record, settled, engine)
}

/// Makes what was asked for, once the person has agreed to this price a month.
pub async fn make(
    engine: &Engine,
    keeping: &Keeping<'_>,
    ask: &Ask<'_>,
    agreed: Option<Usd>,
    settled: Vec<Settled>,
) -> Result<Kept, Refusal> {
    let record = keeping.make(ask, agreed).await?;
    Kept::done(record, settled, engine)
}
