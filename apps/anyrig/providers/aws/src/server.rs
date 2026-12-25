//! A server and its disk, as AWS describes them.

mod many;

use anyrig_provider_contract::{Bucket, Failure, FailureKind, Kept, Machine, Seen, Thing};
use jiff::Timestamp;
use roxmltree::Node;

use crate::{
    call::{Again, Caller, Params, filters, param},
    refused::Refused,
    tags::Tags,
    xml::{self, Unreadable},
};

/// The tag with the record's ID.
pub(crate) const SERVER: &str = "anyrig-server";
/// The tag that says how far a start came.
pub(crate) const STATE: &str = "anyrig-state";
pub(crate) const PENDING: &str = "pending";
pub(crate) const PROVED: &str = "proved";

/// The states of a server that runs, or that somebody could start again.
const THERE: [&str; 4] = ["pending", "running", "stopping", "stopped"];

/// A server's own ID, with its region in front, because AWS finds it only there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Id<'a> {
    pub(crate) region: &'a str,
    pub(crate) instance: &'a str,
}

impl<'a> Id<'a> {
    pub(crate) fn read(id: &'a str) -> Result<Self, Failure> {
        let parts = id
            .split_once('/')
            .filter(|(_, instance)| is_id(instance, "i-"));
        let (region, instance) = parts.ok_or_else(|| {
            Failure::new(
                FailureKind::Unsupported,
                format!("{id:?} is no ID of a server at AWS"),
            )
        })?;
        Ok(Self { region, instance })
    }
}

/// Such as `i-0123456789abcdef0`. What goes into a request comes from a file that others may have changed.
pub(crate) fn is_id(text: &str, start: &str) -> bool {
    let rest = text.strip_prefix(start).unwrap_or_default();
    (8..=17).contains(&rest.len()) && rest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Server {
    pub(crate) instance: String,
    pub(crate) state: String,
    pub(crate) address: Option<String>,
    pub(crate) server_type: Option<String>,
    /// AWS may take it back.
    pub(crate) is_spot: bool,
    /// Why it ended, in AWS's word.
    pub(crate) reason: Option<String>,
    /// How many CPUs count against a quota.
    pub(crate) cpus: Option<u64>,
    tags: Tags,
    started_at: Timestamp,
    root: Option<String>,
    pub(crate) disks: Vec<Disk>,
}

/// A disk that is attached to a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Disk {
    pub(crate) id: String,
    pub(crate) device: String,
    /// AWS deletes it when it ends the server.
    pub(crate) goes_too: bool,
}

/// The volumes of an account, by their IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Volume {
    pub(crate) id: String,
    pub(crate) status: String,
    /// It stays when the server that it is attached to is ended.
    pub(crate) stays: bool,
}

impl Server {
    fn read(item: Node<'_, '_>) -> Result<Self, Unreadable> {
        let instance = xml::needed(item, "instanceId")?.to_owned();
        if !is_id(&instance, "i-") {
            return Err(format!("{instance:?} is no ID of a server"));
        }
        let mut disks = Vec::new();
        for disk in xml::items(item, "blockDeviceMapping")? {
            disks.push(Disk {
                id: xml::needed(disk, "ebs/volumeId")?.to_owned(),
                device: xml::needed(disk, "deviceName")?.to_owned(),
                goes_too: xml::flag(disk, "ebs/deleteOnTermination")?,
            });
        }
        let time = xml::needed(item, "launchTime")?;
        Ok(Self {
            instance,
            state: xml::needed(item, "instanceState/name")?.to_owned(),
            address: xml::text(item, "ipAddress").map(str::to_owned),
            server_type: xml::text(item, "instanceType").map(str::to_owned),
            is_spot: xml::text(item, "instanceLifecycle") == Some("spot"),
            reason: xml::text(item, "stateReason/code").map(str::to_owned),
            cpus: cpus(item),
            tags: Tags::read(item)?,
            started_at: time
                .parse()
                .map_err(|_| format!("its launchTime is {time}"))?,
            root: xml::text(item, "rootDeviceName").map(str::to_owned),
            disks,
        })
    }

    pub(crate) fn is_there(&self) -> bool {
        THERE.contains(&self.state.as_str())
    }

    /// The disk it was started with. Others were attached later.
    pub(crate) fn own_disk(&self) -> Option<&Disk> {
        self.disks
            .iter()
            .find(|disk| Some(&disk.device) == self.root.as_ref())
    }

    pub(crate) fn machine(&self, region: &str) -> Machine {
        Machine {
            id: format!("{region}/{}", self.instance),
            tag: self.tags.record(),
            // Only a mark that is certainly there takes the right away to end a server whose start died.
            pending: self.tags.get(STATE) != Some(PROVED),
            parts: self
                .own_disk()
                .map(|disk| disk.id.clone())
                .into_iter()
                .collect(),
            started_at: Some(self.started_at),
            price_per_hour: None,
        }
    }
}

/// The cores times what each of them does at once. A server without either is not counted by a guess.
fn cpus(item: Node<'_, '_>) -> Option<u64> {
    let number = |path: &str| xml::text(item, path)?.parse::<u64>().ok();
    number("cpuOptions/coreCount")?.checked_mul(number("cpuOptions/threadsPerCore")?)
}

/// Every server in an answer that has them in groups.
pub(crate) fn servers(root: Node<'_, '_>) -> Result<Vec<Server>, Unreadable> {
    let mut all = Vec::new();
    for group in xml::items(root, "reservationSet")? {
        for item in xml::items(group, "instancesSet")? {
            all.push(Server::read(item)?);
        }
    }
    Ok(all)
}

fn free_disks(root: Node<'_, '_>) -> Result<Vec<Seen>, Unreadable> {
    let mut all = Vec::new();
    for item in xml::items(root, "volumeSet")? {
        let state = xml::needed(item, "status")?.to_owned();
        if state != "available" {
            continue;
        }
        let id = xml::needed(item, "volumeId")?.to_owned();
        all.push(Seen {
            started_at: xml::text(item, "createTime").and_then(|time| time.parse().ok()),
            ..Tags::read(item)?.seen(Thing::Disk, id, state)
        });
    }
    Ok(all)
}

/// The one server in the answer to a start.
pub(crate) fn started(root: Node<'_, '_>) -> Result<Server, Unreadable> {
    match xml::items(root, "instancesSet")?.as_slice() {
        [one] => Server::read(*one),
        all => Err(format!("it has {} servers", all.len())),
    }
}

/// What AWS says about one ID.
pub(crate) enum Known {
    Server(Box<Server>),
    /// AWS knows no such server, said at this time by its own clock. For a while after a start it says so of a
    /// server that runs.
    Nothing(Option<Timestamp>),
}

impl Caller {
    pub(crate) async fn server(&self, id: Id<'_>) -> Result<Known, Refused> {
        let params = vec![param("InstanceId.1", id.instance)];
        let answer = self
            .ec2(id.region, "DescribeInstances", &params, Again::WhenBusy)
            .await;
        let said = match answer {
            Ok(said) => said,
            Err(no) if no.code == "InvalidInstanceID.NotFound" => {
                return Ok(Known::Nothing(no.date));
            }
            Err(other) => return Err(other),
        };
        let mut all = said.read(servers)?;
        Ok(match all.pop() {
            None => Known::Nothing(said.date),
            Some(server) if all.is_empty() && server.instance == id.instance => {
                Known::Server(Box::new(server))
            }
            Some(_) => {
                return Err(crate::refused::unreadable(
                    "DescribeInstances",
                    "it is about another server",
                ));
            }
        })
    }

    /// The servers with this tag that run or could run again.
    pub(crate) async fn tagged(&self, region: &str, tag: &str) -> Result<Vec<Server>, Refused> {
        let name = format!("tag:{SERVER}");
        let params = filters(&[(&name, &[tag]), ("instance-state-name", &THERE)]);
        let found = self
            .all(region, "DescribeInstances", params, servers)
            .await?;
        // What was asked for is looked at again, because a list with others in it would be taken for ours.
        let is_ours = |server: &Server| server.is_there() && server.tags.get(SERVER) == Some(tag);
        Ok(found.into_iter().filter(is_ours).collect())
    }

    /// The servers that run or could run again, the disks that no server holds, and what is kept without a server,
    /// whoever made them.
    pub(crate) async fn everything(&self, region: &str) -> Result<Vec<Seen>, Refused> {
        let servers = filters(&[("instance-state-name", &THERE)]);
        let disks = filters(&[("status", &["available"])]);
        let (servers, disks, kept, buckets) = tokio::try_join!(
            self.all(region, "DescribeInstances", servers, self::servers),
            self.all(region, "DescribeVolumes", disks, free_disks),
            async {
                let all = self.all_kept(region).await;
                let all = all.map(|all| all.into_iter().map(Kept::seen).collect());
                let what = "images and snapshots";
                Ok(Seen::listed(
                    Thing::Snapshot,
                    what,
                    all.map_err(Failure::from),
                )?)
            },
            async {
                let all = self.all_buckets(region).await;
                let all = all.map(|all| all.into_iter().map(Bucket::seen).collect());
                Ok(Seen::listed(
                    Thing::Bucket,
                    "buckets",
                    all.map_err(Failure::from),
                )?)
            },
        )?;
        let servers = servers.into_iter().filter(Server::is_there);
        let servers = servers.map(|server| Seen {
            started_at: Some(server.started_at),
            server_type: server.server_type,
            pending: server.tags.get(STATE) == Some(PENDING),
            ..server.tags.seen(
                Thing::Server,
                format!("{region}/{}", server.instance),
                server.state,
            )
        });
        Ok(servers.chain(disks).chain(kept).chain(buckets).collect())
    }

    /// Which of these volumes are still there.
    pub(crate) async fn volumes(
        &self,
        region: &str,
        ids: &[String],
    ) -> Result<Vec<Volume>, Refused> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(other) = ids.iter().find(|id| !is_id(id, "vol-")) {
            let why = format!("{other:?} is no ID of a disk at AWS");
            return Err(Failure::new(FailureKind::Unsupported, why).into());
        }
        let ids: Vec<_> = ids.iter().map(String::as_str).collect();
        let params: Params = filters(&[("volume-id", &ids)]);
        let read = |root: Node<'_, '_>| {
            let mut all = Vec::new();
            for item in xml::items(root, "volumeSet")? {
                let mut stays = false;
                for server in xml::items(item, "attachmentSet").unwrap_or_default() {
                    stays |= !xml::flag(server, "deleteOnTermination")?;
                }
                all.push(Volume {
                    id: xml::needed(item, "volumeId")?.to_owned(),
                    status: xml::needed(item, "status")?.to_owned(),
                    stays,
                });
            }
            Ok(all)
        };
        let mut found = self.all(region, "DescribeVolumes", params, read).await?;
        found.retain(|volume| volume.status != "deleted" && ids.contains(&volume.id.as_str()));
        Ok(found)
    }
}
