//! Fills an empty home with invented servers, work, things that are kept and costs, so that the screens can be looked
//! at without a cloud. Nothing in it exists at any provider, and no address in it leads anywhere.
//!
//! ANYRIG_HOME=<an empty folder> cargo run -p anyrig --example samples

mod fleets;
mod jobs;
mod kept;
mod looks;
mod models;
mod money;
mod own;
mod servers;

use std::{collections::BTreeMap, env, error::Error};

use anyrig_base::{files, home::Home, node::Node};
use anyrig_store::{Change, Store};
use anyrig_types::{
    cause::Refusal,
    id::{NodeId, RecordId},
    record::{Body, RECORD_VERSION, Record},
    server::Account,
};
use jiff::{SignedDuration, Timestamp};

const CONFIG: &str = r#"# A sample home. Nothing in it is real.
[defaults]
account = "main"
hours = 4

[caps]
day = 90
month = 900

[accounts.main]
provider = "aws"
profile = "sample-main"
region = "us-east-1"
day = 60

[accounts.research]
provider = "google-cloud"
profile = "sample-research"
region = "europe-west4"
month = 150

[accounts.gpu]
provider = "vast-ai"
profile = "sample-gpu"

[servers.homelab]
ssh = "sample@homelab.invalid"
description = "Workstation in the office, 32 cores and one GPU"
usd_per_hour = "0.12"

[servers.attic]
ssh = "sample@attic.invalid"
description = "Old server for long downloads"

[servers.studio]
ssh = "sample@studio.invalid:2222"
description = "It got a new system last week"

[servers.garage]
ssh = "sample@garage.invalid"
description = "Written by hand, and nobody has confirmed its host key yet"

[pools.quick]
account = "main"
type = "m7i.2xlarge"
ready = 2
hours = 3
idle = "45m"
day = 12

[pools.gpu-warm]
account = "gpu"
need = "gpu=1"
spot = true
idle = "20m"
day = 6
"#;

/// The same numbers on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }
}

struct Samples<'a> {
    write: &'a Change<'a>,
    home: &'a Home,
    node: NodeId,
    dice: Dice,
    now: Timestamp,
    /// Every server that costs money, for the bills.
    rented: Vec<servers::Rented>,
}

/// What a record says beside its body.
struct About<'a> {
    name: &'a str,
    description: &'a str,
    project: &'a str,
    account: Account,
    labels: BTreeMap<String, String>,
    /// Minutes from now.
    created: i64,
    changed: i64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = env::var_os("ANYRIG_HOME").ok_or("Set ANYRIG_HOME to an empty folder")?;
    let home = Home::at(folder.as_ref()).map_err(|e| e.message)?;
    let store = Store::open(&home).map_err(|e| e.message)?;
    let old = store.list(false).map_err(|e| e.message)?;
    if home.config().exists() || !old.sound.is_empty() || !old.damaged.is_empty() {
        return Err("This home is in use. Samples go only into an empty one".into());
    }
    files::write_private(&home.config(), CONFIG.as_bytes()).map_err(|e| e.message)?;
    let node = Node::load(&home).map_err(|e| e.message)?.id;
    store
        .write(|write| {
            let mut samples = Samples {
                write,
                home: &home,
                node: node.clone(),
                dice: Dice(0x2545_f491_4f6c_dd1d),
                now: Timestamp::now(),
                rented: Vec::new(),
            };
            samples.past()?;
            samples.open()?;
            samples.own()?;
            samples.groups()?;
            samples.fleets()?;
            samples.pools()?;
            samples.models()?;
            samples.jobs()?;
            samples.kept()?;
            samples.money()
        })
        .map_err(|e| e.message)?;
    println!("Filled {}", home.root().display());
    Ok(())
}

impl Samples<'_> {
    /// So many minutes from now.
    fn at(&self, minutes: i64) -> Timestamp {
        self.now + SignedDuration::from_mins(minutes)
    }

    fn pick(&mut self, most: i64) -> i64 {
        self.dice.below(most.unsigned_abs().max(1)).cast_signed()
    }

    /// A new ID of this moment.
    fn id(&mut self, minutes: i64) -> RecordId {
        let mut random = [0; 10];
        random[..8].copy_from_slice(&self.dice.below(u64::MAX).to_be_bytes());
        let millis = u64::try_from(self.at(minutes).as_millisecond()).unwrap_or(0);
        RecordId::from_parts(millis, random)
    }

    fn put(&mut self, about: About<'_>, body: Body) -> Result<RecordId, Refusal> {
        let id = self.id(about.created);
        self.put_as(id, about, body)
    }

    fn put_as(&mut self, id: RecordId, about: About<'_>, body: Body) -> Result<RecordId, Refusal> {
        self.write.put(&Record {
            version: RECORD_VERSION,
            id: id.clone(),
            owner: self.node.clone(),
            requester: self.node.clone(),
            name: about.name.to_owned(),
            description: about.description.to_owned(),
            project: (!about.project.is_empty()).then(|| about.project.to_owned()),
            account: about.account,
            labels: about.labels,
            created_at: self.at(about.created),
            changed_at: self.at(about.created.max(about.changed)),
            body,
        })?;
        Ok(id)
    }
}
