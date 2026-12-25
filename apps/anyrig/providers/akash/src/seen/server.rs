//! A deployment as a server of anyrig: found by its tag, looked at, listed, and where ssh answers on it.

use std::path::Path;

use anyrig_provider_contract::{Address, Failure, FailureKind, Machine, Seen, Thing};
use anyrig_types::id::RecordId;
use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    console::{call::Caller, paths, refused::unreadable},
    offer::types::{GIB, Gpu, Rig, Size, gib},
    rental::sdl::{ANYWHERE, REGION, RIG, SSH},
    seen::{
        deployment::{ACTIVE, Deployment},
        ids::Id,
        name::Name,
    },
};

const USER: &str = "root";
/// What stands in place of a lease's state. Such a deployment still holds its deposit.
const NO_LEASE: &str = "no lease";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Forwarded {
    port: u16,
    external_port: u16,
    host: Option<String>,
}

impl Caller {
    /// When it was made. Money is held from then on, so this is never later than what bills.
    ///
    /// A block is known to the Console only after a while, so the Console's own note comes next. The time in
    /// the tag is earlier than both, and then the cost is counted too high and never too low.
    async fn made_at(
        &self,
        one: &Deployment,
        tag: Option<&RecordId>,
    ) -> Result<Timestamp, Failure> {
        if let Some(time) = self.block_time(one.created_at()).await {
            return Ok(time);
        }
        if let Ok(limit) = self.limit(one.dseq()).await
            && let Some(time) = limit.created_at
        {
            return Ok(time);
        }
        let asked = tag.and_then(|tag| i64::try_from(tag.millis()).ok());
        asked
            .and_then(|millis| Timestamp::from_millisecond(millis).ok())
            .ok_or_else(|| unreadable("a deployment", "nothing says when it was made"))
    }

    pub(crate) async fn machine(&self, one: &Deployment) -> Result<Machine, Failure> {
        let mark = one.mark()?;
        let price = one.live_lease().map(|lease| lease.per_hour()).transpose()?;
        Ok(Machine {
            id: one.id()?.to_string(),
            started_at: Some(
                self.made_at(one, mark.as_ref().map(|mark| &mark.tag))
                    .await?,
            ),
            pending: mark.as_ref().is_some_and(|mark| mark.is_pending),
            tag: mark.map(|mark| mark.tag),
            // The disk goes with the lease, and there is nothing else.
            parts: Vec::new(),
            price_per_hour: price,
        })
    }

    /// Every open deployment with exactly this tag, wherever it is. One without a lease is given all the same,
    /// because it holds money and has to be ended too.
    pub(crate) async fn tagged(&self, tag: &RecordId) -> Result<Vec<Machine>, Failure> {
        let mut found = Vec::new();
        for one in self.search(tag.as_str()).await? {
            // The search also finds parts of a name.
            if one.mark()?.is_some_and(|mark| mark.tag == *tag) && !one.is_closed() {
                found.push(self.machine(&one).await?);
            }
        }
        Ok(found)
    }

    /// The server while it runs. A provider can close its lease and leave the deployment open, and then the
    /// server is gone with its files, although the deposit stays until the deployment is ended too.
    pub(crate) async fn look(&self, id: &Id) -> Result<Option<Machine>, Failure> {
        let one = self.known(id).await?;
        if one.is_closed() || one.live_lease().is_none() {
            return Ok(None);
        }
        self.machine(&one).await.map(Some)
    }

    pub(crate) async fn address(&self, id: &Id) -> Result<Option<Address>, Failure> {
        let one = self.known(id).await?;
        let lease = one.leases.iter().find(|lease| lease.state == ACTIVE);
        lease
            .and_then(|lease| lease.status.as_ref())
            .map_or(Ok(None), address)
    }

    /// Takes the pending mark out of the name. A name alone changes nothing about the container.
    pub(crate) async fn mark_proved(&self, id: &Id) -> Result<(), Failure> {
        let mark = self.known(id).await?.mark()?;
        let Some(mark) = mark else {
            return Err(Failure::new(
                FailureKind::NotAllowed,
                format!(
                    "Deployment {} on Akash does not have the name that anyrig gave it",
                    id.dseq
                ),
            ));
        };
        let proved = Name {
            is_pending: false,
            ..mark
        };
        let body = json!({ "data": { "name": proved.text() } });
        // What came of it is read back, so the answer itself does not count, and neither does a lost one.
        let asked = self
            .change::<Value>("PATCH", &paths::deployment(&id.dseq), Some(&body))
            .await;
        if self.known(id).await?.mark()? == Some(proved) {
            return Ok(());
        }
        let why = asked.err().map(|why| why.failure);
        Err(why.unwrap_or_else(|| unreadable("a new name", "it still has the old one")))
    }

    /// Every open deployment of this region, whoever made it. One without a region counts to `anywhere`, and so
    /// does one whose region the Console does not list, because nobody would ask for that region. When the list
    /// cannot be read none of them counts as listed, because twice is better than never.
    pub(crate) async fn everything(
        &self,
        folder: &Path,
        region: &str,
    ) -> Result<Vec<Seen>, Failure> {
        let open = self.list(ACTIVE, None).await?;
        let catalog = match region {
            ANYWHERE => self.catalog(folder).await.ok(),
            _ => None,
        };
        let is_listed = |region: &str| {
            let mut lists = catalog.iter();
            lists.any(|catalog| catalog.regions.contains_key(region))
        };
        let mut all = Vec::new();
        for one in open {
            let own = region_of(&one).unwrap_or(ANYWHERE);
            if own == region || (region == ANYWHERE && !is_listed(own)) {
                all.push(self.seen(&one).await?);
            }
        }
        Ok(all)
    }

    async fn seen(&self, one: &Deployment) -> Result<Seen, Failure> {
        let mark = one.mark()?;
        let lease = one.live_lease();
        Ok(Seen {
            thing: if lease.is_some() {
                Thing::Server
            } else {
                Thing::Group
            },
            id: one.id()?.to_string(),
            pending: mark.as_ref().is_some_and(|mark| mark.is_pending),
            name: one.name()?.map(str::to_owned),
            project: mark.as_ref().and_then(|mark| mark.project.clone()),
            planned_end: mark.as_ref().map(|mark| mark.end),
            tag: mark.map(|mark| mark.tag),
            server_type: rig_of(one).map(|rig| rig.name()),
            state: lease
                .map_or(NO_LEASE, |lease| lease.state.as_str())
                .to_owned(),
            started_at: self.block_time(one.created_at()).await,
            bytes: None,
            // One that is paid in another coin is shown without a price, and never as free.
            price_per_hour: lease.and_then(|lease| lease.per_hour().ok()),
        })
    }
}

/// Where the provider let ssh out. It picks the port, and other people's containers have the ones beside it.
fn address(status: &Value) -> Result<Option<Address>, Failure> {
    let ports = &status["forwarded_ports"][RIG];
    if ports.is_null() {
        return Ok(None);
    }
    let ports: Vec<Forwarded> =
        Deserialize::deserialize(ports).map_err(|why| unreadable("the ports of a server", why))?;
    let Some(ssh) = ports.into_iter().find(|one| one.port == SSH) else {
        return Ok(None);
    };
    let Some(host) = ssh.host.filter(|host| !host.is_empty()) else {
        return Ok(None);
    };
    // It goes into the file that ssh reads.
    let is_plain = |c: char| c.is_ascii_alphanumeric() || ".:-".contains(c);
    if !host.chars().all(is_plain) || host.starts_with('-') || ssh.external_port == 0 {
        let why = format!("ssh is at {host:?}, port {}", ssh.external_port);
        return Err(unreadable("the address of a server", why));
    }
    Ok(Some(Address {
        host,
        port: ssh.external_port,
        user: USER.to_owned(),
    }))
}

fn region_of(one: &Deployment) -> Option<&str> {
    let wanted = one
        .groups
        .first()?
        .pointer("/group_spec/requirements/attributes")?;
    let region = wanted
        .as_array()?
        .iter()
        .find(|pair| pair["key"] == REGION)?;
    region["value"].as_str()
}

/// The type of anyrig that this is exactly. Nothing for any other machine, and for one that cannot be read.
fn rig_of(one: &Deployment) -> Option<Rig> {
    let [group] = one.groups.as_slice() else {
        return None;
    };
    let [unit] = group
        .pointer("/group_spec/resources")?
        .as_array()?
        .as_slice()
    else {
        return None;
    };
    if unit["count"].as_u64()? != 1 {
        return None;
    }
    let machine = &unit["resource"];
    let whole = |number: u64, by: u64| {
        number
            .is_multiple_of(by)
            .then(|| u32::try_from(number / by).ok())
            .flatten()
    };
    let [disk] = machine["storage"].as_array()?.as_slice() else {
        return None;
    };
    let size = Size {
        cpus: whole(number(&machine["cpu"]["units"])?, 1000)?,
        memory_gib: whole(number(&machine["memory"]["quantity"])?, GIB)?,
        disk_gib: whole(number(&disk["quantity"])?, GIB)?,
    };
    let count = u32::try_from(number(&machine["gpu"]["units"])?).ok()?;
    let rig = if count == 0 {
        Rig::cpu(size.cpus)
    } else {
        let [card] = machine["gpu"]["attributes"].as_array()?.as_slice() else {
            return None;
        };
        let card = card["key"].as_str()?.strip_prefix("vendor/nvidia/model/")?;
        let (model, memory) = card.split_once("/ram/")?;
        let gpu = Gpu {
            model: model.to_owned(),
            memory_gib: gib(memory)?,
        };
        Rig::gpu(count, gpu)
    };
    (rig.size == size && Rig::read(&rig.name()).as_ref() == Some(&rig)).then_some(rig)
}

/// A number of the network: plain, or once more packed as base64.
fn number(value: &Value) -> Option<u64> {
    let text = value["val"].as_str()?;
    text.parse().ok().or_else(|| {
        let packed = STANDARD.decode(text).ok()?;
        std::str::from_utf8(&packed).ok()?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_goes_only_to_the_port_of_ssh_and_to_a_plain_host() {
        let status = |host: &str| {
            json!({ "forwarded_ports": { "rig": [
                { "port": 80, "externalPort": 31000, "host": "other.example.com" },
                { "port": 22, "externalPort": 31022, "host": host, "available": 1 },
            ] } })
        };
        let found = address(&status("provider.example.com")).expect("an answer");
        let found = found.expect("an address");
        assert_eq!(
            (found.host.as_str(), found.port),
            ("provider.example.com", 31022)
        );
        for wrong in ["a b; rm", "-oProxyCommand=x", "a\nb", "%h"] {
            address(&status(wrong)).expect_err(wrong);
        }
        let none = json!({ "forwarded_ports": {}, "services": {} });
        assert_eq!(address(&none), Ok(None));
    }
}
