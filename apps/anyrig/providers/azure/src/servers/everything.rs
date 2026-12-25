//! Everything in a region that costs money, whoever made it. It is only looked at, and nothing here is a proof.

use std::collections::{BTreeMap, BTreeSet};

use anyrig_provider_contract::{Bucket, Failure, Kept, KeptKind, Seen, Thing};
use anyrig_types::id::RecordId;
use jiff::Timestamp;
use serde_json::Value;

use crate::{
    call::Caller,
    group::{
        COMPUTE_API, DISKS_API, END, GROUPS_API, Id, NAME, NETWORK_API, Own, PROJECT, STATE, TAG,
        is_uuid, region, tag_in, tags_of,
    },
    kept::image::snapshot_id,
    price::DISK,
    refused::Refused,
    server::{part, power},
    value::{at, needed, text, time},
};

/// A state that Azure did not say.
const NOT_KNOWN: &str = "not known";
const GIB: u64 = 1 << 30;
const WHAT: &str = "list what costs money";

impl Caller {
    pub(crate) async fn everything(&self, place: &str) -> Result<Vec<Seen>, Failure> {
        let place = region(place)?;
        let sub = self.subscription();
        let compute = format!("{sub}/providers/Microsoft.Compute");
        let machines = format!("{compute}/virtualMachines?{COMPUTE_API}");
        let states = format!("{machines}&statusOnly=true");
        let disks = format!("{compute}/disks?{DISKS_API}");
        let snapshots = format!("{compute}/snapshots?{DISKS_API}");
        let addresses =
            format!("{sub}/providers/Microsoft.Network/publicIPAddresses?{NETWORK_API}");
        let groups = format!("{sub}/resourcegroups?{GROUPS_API}");
        let all = async {
            let all = tokio::try_join!(
                self.all(&machines, "list the servers"),
                self.all(&states, "list the states of the servers"),
                self.all(&disks, "list the disks"),
                self.all(&snapshots, "list the snapshots"),
                self.all(&addresses, "list the addresses"),
                self.all(&groups, "list the groups"),
            );
            Ok(all?)
        };
        let (all, kept_here) = tokio::try_join!(all, self.images_and_buckets(place))?;
        let (machines, states, disks, snapshots, addresses, groups) = all;
        let pending = pending(&groups);
        let states = powers(&states);
        let here = |value: &&Value| text(value, "location").is_some_and(|its| its == place);
        let mut all = Vec::new();
        // The paths of what is listed, and those of the machines that are freed.
        let (mut listed, mut freed) = (Vec::new(), BTreeSet::new());
        for machine in machines.iter().filter(here) {
            let mut seen = seen(Thing::Server, machine, &pending)?;
            let path = path_of(machine)?;
            let state = states.get(&path);
            if state.is_some_and(|state| state.starts_with("dealloc")) {
                freed.insert(path.clone());
            }
            listed.push(path);
            seen.state = state.cloned().unwrap_or_else(|| NOT_KNOWN.to_owned());
            seen.server_type =
                text(machine, "properties/hardwareProfile/vmSize").map(str::to_owned);
            seen.started_at = time(machine, "properties/timeCreated");
            all.push(seen);
        }
        for disk in disks.iter().filter(here) {
            let holder = text(disk, "managedBy").map(str::to_ascii_lowercase);
            // A disk of a freed machine bills on too, so it is shown beside it.
            let is_held = holder.is_some_and(|holder| !freed.contains(&holder));
            if !is_held {
                all.push(kept(Thing::Disk, disk, "properties/diskState", &pending)?);
                listed.push(path_of(disk)?);
            }
        }
        for snapshot in snapshots.iter().filter(here) {
            all.push(kept(
                Thing::Snapshot,
                snapshot,
                "properties/provisioningState",
                &pending,
            )?);
            listed.push(path_of(snapshot)?);
        }
        for address in addresses.iter().filter(here) {
            // One that a server uses is in the price of that server.
            let is_free = at(address, "properties/ipConfiguration").is_none_or(Value::is_null);
            let mut seen = seen(Thing::Address, address, &pending)?;
            let path = path_of(address)?;
            let is_of_freed = freed.iter().any(|machine| same_group(machine, &path));
            if is_free || is_of_freed {
                seen.state = text(address, "properties/ipAddress")
                    .unwrap_or(NOT_KNOWN)
                    .to_owned();
                all.push(seen);
                listed.push(path);
            }
        }
        all.extend(kept_here);
        all.extend(lone_groups(&groups, place, &listed, &pending)?);
        self.add_prices(place, &mut all);
        Ok(all)
    }

    async fn images_and_buckets(&self, place: &str) -> Result<Vec<Seen>, Failure> {
        // A snapshot is listed by its path already, whoever made it.
        let is_image = |one: &Kept| one.kind == KeptKind::Image;
        let (images, buckets) = tokio::join!(self.kept_here(place), self.all_buckets(Some(place)));
        let images = images.map(|all| all.into_iter().filter(is_image).map(Kept::seen).collect());
        let buckets = buckets.map(|all| all.into_iter().map(Bucket::seen).collect());
        let mut all = Seen::listed(Thing::Image, "images", images)?;
        all.extend(Seen::listed(Thing::Bucket, "buckets", buckets)?);
        Ok(all)
    }

    /// The prices that are on this computer already. A look asks for none, because the list is long.
    fn add_prices(&self, place: &str, all: &mut [Seen]) {
        let Some(prices) = self.kept_prices(place) else {
            return;
        };
        for seen in all {
            seen.price_per_hour = match seen.thing {
                Thing::Server if seen.state.starts_with("dealloc") => None,
                Thing::Server => {
                    let size = seen.server_type.as_deref();
                    // Another disk or none at all may hang on a machine that anyrig did not make.
                    let is_ours = seen.tag.is_some();
                    size.filter(|_| is_ours)
                        .and_then(|size| prices.most(size, DISK))
                }
                Thing::Address => prices.address_hour(),
                _ => None,
            };
        }
    }
}

/// The groups of anyrig in which nothing lies that is listed by itself. One may hold a server that Azure is still
/// making.
fn lone_groups(
    groups: &[Value],
    place: &str,
    listed: &[String],
    pending: &BTreeSet<RecordId>,
) -> Result<Vec<Seen>, Refused> {
    let mut lone = Vec::new();
    for group in groups
        .iter()
        .filter(|group| text(group, "location") == Some(place))
    {
        let mut seen = seen(Thing::Group, group, pending)?;
        let Some(tag) = text(group, "name").and_then(tag_in) else {
            continue;
        };
        let path = path_of(group)?;
        if listed.iter().any(|one| same_group(one, &path)) {
            continue;
        }
        seen.id = Id::text(&tag, None);
        seen.state = text(group, "properties/provisioningState")
            .unwrap_or(NOT_KNOWN)
            .to_owned();
        lone.push(seen);
    }
    Ok(lone)
}

/// The records whose group says that its start is not finished. Only the group carries that.
fn pending(groups: &[Value]) -> BTreeSet<RecordId> {
    let one = |group: &Value| {
        let tags = tags_of(group);
        let is_pending = tags.get(STATE).map(String::as_str) == Some(crate::group::PENDING);
        tags.get(TAG).filter(|_| is_pending)?.parse().ok()
    };
    groups.iter().filter_map(one).collect()
}

fn powers(states: &[Value]) -> BTreeMap<String, String> {
    let one = |machine: &Value| {
        let path = path_of(machine).ok()?;
        Some((path, power(at(machine, "properties/instanceView")?)?))
    };
    states.iter().filter_map(one).collect()
}

/// Azure's path of a thing, in small letters, because Azure itself writes the same path in several ways.
fn path_of(value: &Value) -> Result<String, Refused> {
    Ok(needed(value, "id", WHAT)?.to_ascii_lowercase())
}

/// The group in a path.
fn group_in(path: &str) -> Option<&str> {
    path.split('/').nth(4)
}

fn same_group(one: &str, other: &str) -> bool {
    group_in(one).is_some() && group_in(one) == group_in(other)
}

/// The ID under which anyrig keeps something that it made, because whose a thing is goes by that ID. `None` for
/// everything else, which goes by Azure's path.
fn kept_id(thing: Thing, value: &Value) -> Option<String> {
    let path = path_of(value).ok()?;
    let own = match thing {
        Thing::Server => Own::Server,
        Thing::Disk => Own::Disk,
        Thing::Address => Own::Address,
        Thing::Snapshot => return snapshot_id(&path),
        _ => return None,
    };
    let tag = tag_in(group_in(&path)?)?;
    let end = format!("/{}/{}", own.kind(), own.name()).to_ascii_lowercase();
    if !path.ends_with(&end) {
        return None;
    }
    if own != Own::Server {
        return part(own, value).ok();
    }
    let vm = text(value, "properties/vmId").filter(|vm| is_uuid(vm))?;
    Some(Id::text(&tag, Some(&vm.to_ascii_lowercase())))
}

fn seen(thing: Thing, value: &Value, pending: &BTreeSet<RecordId>) -> Result<Seen, Refused> {
    let path = needed(value, "id", WHAT)?;
    let tags = tags_of(value);
    let tag: Option<RecordId> = tags.get(TAG).and_then(|tag| tag.parse().ok());
    let own_name = text(value, "name").map(str::to_owned);
    let end: Option<Timestamp> = tags.get(END).and_then(|end| end.parse().ok());
    Ok(Seen {
        thing,
        id: kept_id(thing, value).unwrap_or_else(|| path.to_owned()),
        pending: tag.as_ref().is_some_and(|tag| pending.contains(tag)),
        tag,
        name: tags.get(NAME).cloned().or(own_name),
        project: tags.get(PROJECT).cloned(),
        server_type: None,
        state: NOT_KNOWN.to_owned(),
        started_at: None,
        planned_end: end,
        bytes: None,
        price_per_hour: None,
    })
}

fn kept(
    thing: Thing,
    value: &Value,
    state: &str,
    pending: &BTreeSet<RecordId>,
) -> Result<Seen, Refused> {
    let mut seen = seen(thing, value, pending)?;
    let gib = at(value, "properties/diskSizeGB").and_then(Value::as_u64);
    seen.state = text(value, state).unwrap_or(NOT_KNOWN).to_owned();
    seen.started_at = time(value, "properties/timeCreated");
    seen.bytes = gib.and_then(|gib| gib.checked_mul(GIB));
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TAG_TEXT: &str = "rec_00000000000000000000000000";
    const ONE: &str = "0a1b2c3d-0000-0000-0000-00000000000f";

    /// A thing in this group. Azure writes the group of a disk in capital letters now and then.
    fn thing(group: &str, kind: &str, name: &str) -> Value {
        let path = format!("/subscriptions/a/resourceGroups/{group}/providers/{kind}/{name}");
        json!({ "id": path, "name": name, "properties": {
            "vmId": ONE.to_ascii_uppercase(), "uniqueId": ONE, "resourceGuid": ONE,
        } })
    }

    #[test]
    fn what_a_start_made_goes_by_the_id_that_is_kept_of_it() {
        let group = format!("ANYRIG-{}", TAG_TEXT.to_ascii_uppercase());
        let id = |thing_is: Thing, own: Own, group: &str, name: &str| {
            let thing = thing(group, own.kind(), name);
            seen(thing_is, &thing, &BTreeSet::new()).expect("read").id
        };
        for (is, own, kept) in [
            (
                Thing::Server,
                Own::Server,
                format!("anyrig-{TAG_TEXT}/{ONE}"),
            ),
            (Thing::Disk, Own::Disk, format!("disk/{ONE}")),
            (Thing::Address, Own::Address, format!("address/{ONE}")),
        ] {
            assert_eq!(id(is, own, &group, own.name()), kept);
            for (group, name) in [(group.as_str(), "other"), ("theirs", own.name())] {
                let path = id(is, own, group, name);
                assert!(path.starts_with("/subscriptions/"), "{path}");
            }
        }
        let snapshot = thing(
            "anyrig-images-eastus",
            "Microsoft.Compute/snapshots",
            TAG_TEXT,
        );
        let snapshot = seen(Thing::Snapshot, &snapshot, &BTreeSet::new()).expect("read");
        assert_eq!(snapshot.id, format!("snapshot/eastus/{TAG_TEXT}"));
    }

    #[test]
    fn a_group_is_listed_only_when_nothing_in_it_is() {
        let group = json!({
            "id": format!("/subscriptions/a/resourceGroups/anyrig-{TAG_TEXT}"),
            "name": format!("anyrig-{TAG_TEXT}"), "location": "eastus",
        });
        let lone = |listed: &[String]| {
            let groups = std::slice::from_ref(&group);
            lone_groups(groups, "eastus", listed, &BTreeSet::new()).expect("read")
        };
        assert_eq!(lone(&[])[0].id, format!("anyrig-{TAG_TEXT}/none"));
        let disk = thing(&format!("anyrig-{TAG_TEXT}"), Own::Disk.kind(), "disk");
        assert_eq!(lone(&[path_of(&disk).expect("a path")]), []);
    }
}
