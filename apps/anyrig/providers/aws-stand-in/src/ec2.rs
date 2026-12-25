//! The servers and disks of the fake cloud, as EC2 describes them.

use anyrig_base::clock::Clock;
use anyrig_fake::{Held, REGION, TYPE};
use anyrig_provider_contract::{Keys, Order, Provider};
use anyrig_types::server::Capacity;
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::{SignedDuration, Timestamp};

use crate::{
    No, State, no, ready,
    wire::{Answer, Asked},
};

mod types;

/// How long AWS shows a server that has ended.
const SHOWN: SignedDuration = SignedDuration::from_hours(1);
pub(crate) const ROOT: &str = "/dev/sda1";
const NETWORK: &str = "vpc-0a1b2c3d";
pub(crate) const IMAGE: &str = "ami-0a1b2c3d4e5f60718";

impl State {
    pub(crate) fn ec2(&mut self, asked: &Asked) -> Result<Answer, No> {
        if asked.field("DryRun") == Some("true") && asked.action != "RunInstances" {
            return Err(only_tried());
        }
        if asked.region != REGION {
            return Ok(said(
                asked,
                "<reservationSet/><volumeSet/><spotPriceHistorySet/><instanceTypeSet/><imagesSet/><snapshotSet/>",
            ));
        }
        match asked.action.as_str() {
            "RunInstances" => self.start(asked),
            "DescribeInstances" => self.servers(asked),
            "DescribeInstanceAttribute" => self.when_off(asked),
            "DescribeVolumes" => self.volumes(asked),
            "TerminateInstances" => self.end(asked),
            "DeleteVolume" => self.delete(asked),
            "CreateTags" => self.tag(asked),
            "DescribeInstanceTypes" => self.types(asked),
            "CreateImage" | "CreateSnapshot" | "DeregisterImage" | "DeleteSnapshot"
            | "DescribeSnapshots" => self.keep(asked),
            "DescribeImages" if asked.field("ImageId.1") != Some(IMAGE) => self.keep(asked),
            "DescribeImages" => {
                let root =
                    format!("<imageId>{IMAGE}</imageId><rootDeviceName>{ROOT}</rootDeviceName>");
                Ok(said(asked, &list("imagesSet", [root])))
            }
            "DescribeVpcs" => {
                let has = self.account.has_network;
                let network =
                    has.then(|| format!("<vpcId>{NETWORK}</vpcId><isDefault>true</isDefault>"));
                Ok(said(asked, &list("vpcSet", network)))
            }
            "DescribeSecurityGroups" => self.groups(asked),
            "DescribeSpotPriceHistory" => {
                let price = |(kind, system)| {
                    format!(
                        "<instanceType>{kind}</instanceType><productDescription>{system}</productDescription>\
                         <spotPrice>0.100000</spotPrice><timestamp>2026-01-01T00:00:00.000Z</timestamp>\
                         <availabilityZone>{REGION}a</availabilityZone>"
                    )
                };
                let only = asked.filter("instance-type");
                let has = only.is_none_or(|names| names.contains(&TYPE));
                let all = [(TYPE, "Linux/UNIX"), (TYPE, "Linux/UNIX")].map(price);
                let all = if has { all.into() } else { Vec::new() };
                Ok(self.page(asked, "spotPriceHistorySet", all))
            }
            other => Err(no(400, "InvalidAction", other)),
        }
    }

    /// One page of a list. The token of the next one is where it begins.
    fn page(&self, asked: &Asked, name: &str, all: Vec<String>) -> Answer {
        let from: usize = asked
            .field("NextToken")
            .and_then(|from| from.parse().ok())
            .unwrap_or(0);
        let to = (from + self.page).min(all.len());
        let next = if to < all.len() {
            format!("<nextToken>{to}</nextToken>")
        } else {
            String::new()
        };
        let entries = all.get(from..to).unwrap_or_default().to_vec();
        said(asked, &format!("{}{next}", list(name, entries)))
    }

    fn start(&mut self, asked: &Asked) -> Result<Answer, No> {
        let token = asked.field("ClientToken").unwrap_or_default().to_owned();
        let mut wanted = asked.fields.clone();
        wanted.retain(|(name, _)| name != "NextToken");
        if let Some((first, id)) = self.starts.get(&token) {
            if *first != wanted {
                return Err(no(
                    400,
                    "IdempotentParameterMismatch",
                    "another request had this token",
                ));
            }
            let held = self.fake.held().into_iter().find(|held| held.id == *id);
            let held =
                held.ok_or_else(|| no(400, "IdempotentInstanceTerminated", "it has ended"))?;
            return Ok(self.started(asked, &held, true));
        }
        let field = |name: &str| asked.field(name).unwrap_or_default();
        let tag = |name: &str| {
            let all = asked.fields.iter();
            let mut keys = all
                .filter(|(key, value)| key.starts_with("TagSpecification.1.Tag.") && value == name);
            let key = keys.next().map(|(key, _)| key.replace(".Key", ".Value"));
            key.and_then(|key| asked.field(&key)).unwrap_or_default()
        };
        let boot = BASE64_STANDARD
            .decode(field("UserData"))
            .unwrap_or_default();
        let boot =
            String::from_utf8(boot).map_err(|_| no(400, "InvalidUserData.Malformed", "no text"))?;
        let server = tag("anyrig-server").parse();
        let order = Order {
            tag: server.map_err(|_| no(400, "InvalidParameterValue", "no tag with an ID"))?,
            name: tag("Name").to_owned(),
            project: Some(tag("anyrig-project").to_owned()).filter(|tag| !tag.is_empty()),
            server_type: field("InstanceType").to_owned(),
            region: asked.region.clone(),
            capacity: match field("InstanceMarketOptions.MarketType") {
                "spot" => Capacity::Spot,
                _ => Capacity::OnDemand,
            },
            end: end(&boot).unwrap_or(Timestamp::MAX),
            keys: Keys {
                login: String::new(),
                host: String::new(),
            },
            boot,
            wishes: anyrig_provider_contract::Wishes::default(),
        };
        if asked.field("DryRun") == Some("true") {
            ready(self.fake.may_start(&order)).map_err(|mut all| all.remove(0))?;
            return Err(only_tried());
        }
        let made = ready(self.fake.start(&order));
        // Also a start whose answer is lost has happened, and its token says so.
        let held = self
            .fake
            .held()
            .into_iter()
            .filter(|held| held.tag.as_ref() == Some(&order.tag));
        let newest = held.max_by(|a, b| a.id.cmp(&b.id));
        if let Some(held) = &newest {
            self.starts.insert(token, (wanted, held.id.clone()));
            if field("InstanceInitiatedShutdownBehavior") != "terminate" {
                self.stops.insert(held.id.clone());
            }
            if field("BlockDeviceMapping.1.Ebs.DeleteOnTermination") != "true"
                || field("BlockDeviceMapping.1.DeviceName") != ROOT
            {
                self.leaves_disk.insert(held.id.clone());
            }
        }
        made?;
        let held = newest.ok_or_else(|| no(500, "InternalError", "it is not there"))?;
        Ok(self.started(asked, &held, false))
    }

    /// The answer to a start. It comes before the server has its disk or an address.
    fn started(&self, asked: &Asked, held: &Held, is_again: bool) -> Answer {
        let mut held = held.clone();
        if !is_again {
            held.disks.clear();
            held.address = None;
        }
        said(asked, &list("instancesSet", [self.describe(&held)]))
    }

    fn servers(&mut self, asked: &Asked) -> Result<Answer, No> {
        let now = self.fake.now();
        let is_shown = |held: &Held| {
            held.gone_at
                .is_none_or(|gone| now.duration_since(gone) < SHOWN)
        };
        let ids: Vec<_> = asked.list("InstanceId").into_iter().map(full).collect();
        let mut found = self.fake.held();
        found.retain(is_shown);
        if let Some(tags) = asked.filter("tag:anyrig-server") {
            for tag in tags {
                if let Ok(tag) = tag.parse() {
                    ready(self.fake.find(&tag, &asked.region))?;
                }
                found.retain(|held| held.tag.as_ref().is_some_and(|own| own.as_str() == tag));
            }
        }
        if ids.is_empty() && asked.filter("tag:anyrig-server").is_none() {
            ready(self.fake.everything(&asked.region))?;
        }
        if let Some(states) = asked.filter("instance-state-name") {
            found.retain(|held| states.contains(&state(held).1));
        }
        if !ids.is_empty() {
            found.retain(|held| ids.contains(&held.id));
            if found.is_empty() {
                return Err(not_found(&ids[0]));
            }
        }
        let group = |held: &Held| list("instancesSet", [self.describe(held)]);
        let all = found.iter().map(group).collect();
        Ok(self.page(asked, "reservationSet", all))
    }

    fn describe(&self, held: &Held) -> String {
        let (code, state) = state(held);
        let disks = held.disks.iter().enumerate().map(|(i, disk)| {
            let device = if i == 0 { ROOT.to_owned() } else { format!("/dev/sd{}", (b'e' + i as u8) as char) };
            let goes_too = i == 0 && !self.keeps_disk(&held.id);
            format!(
                "<deviceName>{device}</deviceName><ebs><volumeId>{disk}</volumeId><status>attached</status>\
                 <deleteOnTermination>{goes_too}</deleteOnTermination></ebs>"
            )
        });
        let disks = if held.gone_at.is_some() {
            Vec::new()
        } else {
            disks.collect()
        };
        let address = held
            .address
            .as_ref()
            .map(|address| format!("<ipAddress>{}</ipAddress>", address.host));
        format!(
            "<instanceId>{}</instanceId><imageId>{IMAGE}</imageId><instanceState><code>{code}</code><name>{state}\
             </name></instanceState><instanceType>{}</instanceType><launchTime>{}</launchTime>{}\
             <rootDeviceType>ebs</rootDeviceType><rootDeviceName>{ROOT}</rootDeviceName>{}{}",
            short(&held.id),
            held.server_type,
            time(held.started_at),
            address.unwrap_or_default(),
            list("blockDeviceMapping", disks),
            tags(held),
        )
    }

    fn keeps_disk(&self, id: &str) -> bool {
        self.fake.disks_stay() || self.leaves_disk.contains(id)
    }

    fn when_off(&mut self, asked: &Asked) -> Result<Answer, No> {
        let id = self.running(asked.field("InstanceId"))?.id;
        ready(self.fake.ends_when_off(&id, &[]))?;
        let when_off = if self.stops.contains(&id) {
            "stop"
        } else {
            "terminate"
        };
        let body = format!(
            "<instanceId>{}</instanceId><instanceInitiatedShutdownBehavior><value>{when_off}</value>\
             </instanceInitiatedShutdownBehavior>",
            short(&id)
        );
        Ok(said(asked, &body))
    }

    /// The server that a request names, while it runs.
    pub(crate) fn running(&self, id: Option<&str>) -> Result<Held, No> {
        let id = full(id.unwrap_or_default());
        let mut all = self.fake.held().into_iter();
        let held = all.find(|held| held.id == id && held.gone_at.is_none());
        held.ok_or_else(|| not_found(&id))
    }

    fn volumes(&self, asked: &Asked) -> Result<Answer, No> {
        let wanted = asked.filter("volume-id");
        let held = self.fake.held();
        let is_free = |disk: &String| {
            let runs = |held: &Held| held.gone_at.is_none() && held.disks.contains(disk);
            !held.iter().any(runs)
        };
        let describe = |disk: &String| {
            let runs = |held: &&Held| held.gone_at.is_none() && held.disks.contains(disk);
            let (status, server) = match held.iter().find(runs) {
                Some(held) => {
                    let goes_too = held.disks.first() == Some(disk) && !self.keeps_disk(&held.id);
                    let server = format!(
                        "<instanceId>{}</instanceId><deleteOnTermination>{goes_too}</deleteOnTermination>",
                        short(&held.id)
                    );
                    ("in-use", Some(server))
                }
                None => ("available", None),
            };
            let its = held.iter().find(|held| held.disks.first() == Some(disk));
            let made = its.map(|its| format!("<createTime>{}</createTime>", time(its.started_at)));
            format!(
                "<volumeId>{disk}</volumeId><size>30</size><status>{status}</status>{}{}{}",
                made.unwrap_or_default(),
                list("attachmentSet", server),
                its.map(tags).unwrap_or_default()
            )
        };
        let disks = self.fake.disks();
        let all = disks
            .iter()
            .filter(|disk| match &wanted {
                Some(wanted) => wanted.contains(&disk.as_str()),
                None => asked.filter("status") == Some(vec!["available"]) && is_free(disk),
            })
            .map(describe);
        Ok(self.page(asked, "volumeSet", all.collect()))
    }

    fn end(&mut self, asked: &Asked) -> Result<Answer, No> {
        let id = full(asked.field("InstanceId.1").unwrap_or_default());
        let now = self.fake.now();
        let mut all = self.fake.held().into_iter();
        let held = all.find(|held| {
            held.id == id
                && held
                    .gone_at
                    .is_none_or(|gone| now.duration_since(gone) < SHOWN)
        });
        let held = held.ok_or_else(|| not_found(&id))?;
        let goes_too = !self.keeps_disk(&id);
        let disks: Vec<_> = held
            .disks
            .first()
            .filter(|_| goes_too)
            .cloned()
            .into_iter()
            .collect();
        ready(self.fake.end(&id, &disks))?;
        let body = format!(
            "<instanceId>{}</instanceId><currentState><code>32</code><name>shutting-down</name></currentState>",
            short(&id)
        );
        Ok(said(asked, &list("instancesSet", [body])))
    }

    fn delete(&mut self, asked: &Asked) -> Result<Answer, No> {
        let id = asked.field("VolumeId").unwrap_or_default().to_owned();
        if !self.fake.disks().contains(&id) {
            return Err(no(
                400,
                "InvalidVolume.NotFound",
                format!("The volume '{id}' does not exist."),
            ));
        }
        let is_held = |held: &Held| held.gone_at.is_none() && held.disks.contains(&id);
        if self.fake.held().iter().any(is_held) {
            return Err(no(
                400,
                "VolumeInUse",
                format!("Volume {id} is currently attached"),
            ));
        }
        ready(self.fake.end("", &[id]))?;
        Ok(said(asked, "<return>true</return>"))
    }

    fn tag(&mut self, asked: &Asked) -> Result<Answer, No> {
        let id = self.running(asked.field("ResourceId.1"))?.id;
        if (asked.field("Tag.1.Key"), asked.field("Tag.1.Value"))
            != (Some("anyrig-state"), Some("proved"))
        {
            return Err(no(
                400,
                "InvalidParameterValue",
                "the stand-in knows only one tag",
            ));
        }
        ready(self.fake.mark_proved(&id))?;
        Ok(said(asked, "<return>true</return>"))
    }

    fn groups(&self, asked: &Asked) -> Result<Answer, No> {
        if asked.filter("vpc-id") != Some(vec![NETWORK])
            || asked.filter("tag:anyrig-use") != Some(vec!["ssh"])
        {
            return Err(no(
                400,
                "InvalidParameterValue",
                "these are not the groups of anyrig",
            ));
        }
        let group = |(id, is_open): &(&str, bool)| {
            let port = if *is_open { 22 } else { 443 };
            let rule = format!(
                "<ipProtocol>tcp</ipProtocol><fromPort>{port}</fromPort><toPort>{port}</toPort>"
            );
            format!("<groupId>{id}</groupId>{}", list("ipPermissions", [rule]))
        };
        let all = self.account.groups.iter().map(group).collect();
        Ok(self.page(asked, "securityGroupInfo", all))
    }
}

fn only_tried() -> No {
    let why = "Request would have succeeded, but DryRun flag is set.";
    no(412, "DryRunOperation", why)
}

pub(crate) fn time(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string()
}

/// The tags of a server, which its first disk has too.
fn tags(held: &Held) -> String {
    let tag = |key: &str, value: &str| {
        let value = value.replace('&', "&amp;").replace('<', "&lt;");
        format!("<key>{key}</key><value>{value}</value>")
    };
    let mut tags = vec![tag("Name", &held.name)];
    if let Some(server) = &held.tag {
        let how_far = if held.pending { "pending" } else { "proved" };
        tags.push(tag("anyrig-server", server.as_str()));
        tags.push(tag("anyrig-state", how_far));
    }
    tags.extend(
        held.project
            .iter()
            .map(|project| tag("anyrig-project", project)),
    );
    tags.extend(
        held.planned_end
            .map(|end| tag("anyrig-planned-end", &end.to_string())),
    );
    list("tagSet", tags)
}

/// The end that the boot document sets, which is the seventh word of its one command.
fn end(boot: &str) -> Option<Timestamp> {
    let text = boot.strip_prefix("#cloud-config\n")?;
    let boot: serde_json::Value = serde_json::from_str(text).ok()?;
    let second = boot.pointer("/bootcmd/0/6")?.as_str()?;
    Timestamp::from_second(second.parse().ok()?).ok()
}

fn state(held: &Held) -> (u32, &'static str) {
    match held.gone_at {
        Some(_) => (48, "terminated"),
        None if held.is_ending => (32, "shutting-down"),
        None => (16, "running"),
    }
}

/// The fake's ID, which has the region in front.
fn full(id: &str) -> String {
    format!("{REGION}/{id}")
}

fn short(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

fn not_found(id: &str) -> No {
    let why = format!("The instance ID '{}' does not exist", short(id));
    no(400, "InvalidInstanceID.NotFound", why)
}

pub(crate) fn list(name: &str, items: impl IntoIterator<Item = String>) -> String {
    let items: String = items
        .into_iter()
        .map(|item| format!("<item>{item}</item>"))
        .collect();
    if items.is_empty() {
        format!("<{name}/>")
    } else {
        format!("<{name}>{items}</{name}>")
    }
}

pub(crate) fn said(asked: &Asked, body: &str) -> Answer {
    let action = &asked.action;
    Answer::text(
        200,
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{action}Response \
             xmlns=\"http://ec2.amazonaws.com/doc/2016-11-15/\"><requestId>0-0</requestId>{body}</{action}Response>"
        ),
    )
}
