//! Images and snapshots, as EC2 answers for them.

use anyrig_provider_contract::Provider;

use crate::{
    No, State,
    ec2::{ROOT, list, said, time},
    no, ready,
    wire::{Answer, Asked},
};

struct One {
    id: String,
    /// The snapshot below an image.
    snapshot: Option<String>,
    /// AWS's own text about a snapshot.
    about: String,
    tags: Vec<(String, String)>,
    made_at: String,
    /// AWS gave it up.
    has_failed: bool,
}

#[derive(Default)]
pub(crate) struct All {
    ones: Vec<One>,
    /// How many were ever made, because no ID comes twice.
    made: usize,
    /// Images leave their snapshots behind.
    pub(crate) leaves: bool,
    /// Images do not show their snapshots, as while AWS still makes them.
    pub(crate) hides: bool,
    /// Images bill for a system that costs more than Linux.
    pub(crate) has_fee: bool,
    /// AWS gives up what it makes from now on.
    pub(crate) gives_up: bool,
    /// Every account can use these images and snapshots.
    pub(crate) open: Vec<String>,
}

impl All {
    pub(crate) fn ids(&self) -> Vec<String> {
        self.ones.iter().map(|one| one.id.clone()).collect()
    }

    fn new_id(&mut self, start: &str) -> String {
        self.made += 1;
        format!("{start}0a1b2c3d4e5f{:05x}", self.made)
    }
}

impl State {
    pub(crate) fn keep(&mut self, asked: &Asked) -> Result<Answer, No> {
        match asked.action.as_str() {
            "CreateImage" => {
                self.running(asked.field("InstanceId"))?;
                let snapshot = self.add("snap-", None, asked);
                let id = self.add("ami-", Some(snapshot.clone()), asked);
                let server = asked.field("InstanceId").unwrap_or_default();
                let mut ones = self.kept.ones.iter_mut();
                if let Some(below) = ones.find(|one| one.id == snapshot) {
                    below.about = format!("Created by CreateImage({server}) for {id}");
                }
                Ok(said(asked, &format!("<imageId>{id}</imageId>")))
            }
            "CreateSnapshot" => {
                let id = self.add("snap-", None, asked);
                Ok(said(asked, &format!("<snapshotId>{id}</snapshotId>")))
            }
            "DescribeImages" => self.those(asked, "ami-", "ImageId", "InvalidAMIID.NotFound"),
            "DescribeSnapshots" => {
                self.those(asked, "snap-", "SnapshotId", "InvalidSnapshot.NotFound")
            }
            "DeregisterImage" => {
                let image = self.take(asked.field("ImageId"), "InvalidAMIID.NotFound")?;
                let leaves = self.kept.leaves;
                if !leaves {
                    self.kept
                        .ones
                        .retain(|one| Some(&one.id) != image.snapshot.as_ref());
                }
                let code = if leaves { "internal-error" } else { "success" };
                let below = image.snapshot.filter(|_| !self.kept.hides);
                let result =
                    |id| format!("<snapshotId>{id}</snapshotId><returnCode>{code}</returnCode>");
                let results = list("deleteSnapshotResultSet", below.map(result));
                Ok(said(asked, &format!("<return>true</return>{results}")))
            }
            _ => {
                let id = asked.field("SnapshotId");
                let is_used = |one: &One| one.snapshot.as_deref() == id;
                if id.is_some() && self.kept.ones.iter().any(is_used) {
                    return Err(no(400, "InvalidSnapshot.InUse", "an image needs it"));
                }
                self.take(id, "InvalidSnapshot.NotFound")?;
                Ok(said(asked, "<return>true</return>"))
            }
        }
    }

    fn add(&mut self, start: &str, snapshot: Option<String>, asked: &Asked) -> String {
        let id = self.kept.new_id(start);
        let mut tags = Vec::new();
        for i in 1.. {
            let field = |name: &str| asked.field(&format!("TagSpecification.1.Tag.{i}.{name}"));
            let (Some(key), Some(value)) = (field("Key"), field("Value")) else {
                break;
            };
            tags.push((key.to_owned(), value.to_owned()));
        }
        self.kept.ones.push(One {
            id: id.clone(),
            snapshot,
            about: String::new(),
            tags,
            made_at: time(anyrig_base::clock::Clock::now(&self.fake)),
            has_failed: self.kept.gives_up,
        });
        id
    }

    fn take(&mut self, id: Option<&str>, unknown: &'static str) -> Result<One, No> {
        let place = self
            .kept
            .ones
            .iter()
            .position(|one| Some(one.id.as_str()) == id);
        let place = place.ok_or_else(|| no(400, unknown, "there is none"))?;
        Ok(self.kept.ones.remove(place))
    }

    fn those(
        &self,
        asked: &Asked,
        start: &str,
        by: &str,
        unknown: &'static str,
    ) -> Result<Answer, No> {
        let account = ready(self.fake.account_id())?;
        let ids = asked.list(by);
        let tags = asked.filter("tag:anyrig-kept");
        let wants_open = asked.list("RestorableBy") == ["all"];
        let is_asked = |one: &&One| {
            let own = one.tags.iter().find(|(key, _)| key == "anyrig-kept");
            let has = |tags: &Vec<&str>| own.is_some_and(|(_, tag)| tags.contains(&tag.as_str()));
            one.id.starts_with(start)
                && (!wants_open || self.kept.open.contains(&one.id))
                && (ids.is_empty() || ids.contains(&one.id.as_str()))
                && tags.as_ref().is_none_or(has)
        };
        let found: Vec<_> = self.kept.ones.iter().filter(is_asked).collect();
        if found.is_empty() && !ids.is_empty() {
            return Err(no(400, unknown, "there is none"));
        }
        let describe = |one: &&One| {
            let tag =
                |(key, value): &(String, String)| format!("<key>{key}</key><value>{value}</value>");
            let tags = list("tagSet", one.tags.iter().map(tag));
            let (id, at) = (&one.id, &one.made_at);
            let Some(snapshot) = &one.snapshot else {
                let state = if one.has_failed { "error" } else { "completed" };
                return format!(
                    "<snapshotId>{id}</snapshotId><status>{state}</status><ownerId>{account}</ownerId>\
                     <volumeSize>30</volumeSize><startTime>{at}</startTime><description>{}</description>{tags}",
                    one.about
                );
            };
            let disk = format!(
                "<deviceName>{ROOT}</deviceName><ebs><snapshotId>{snapshot}</snapshotId>\
                 <volumeSize>30</volumeSize></ebs>"
            );
            let disk = (!self.kept.hides).then_some(disk);
            let (system, operation) = if self.kept.has_fee {
                ("Red Hat Enterprise Linux", "RunInstances:0010")
            } else {
                ("Linux/UNIX", "RunInstances")
            };
            let state = if one.has_failed {
                "failed"
            } else {
                "available"
            };
            let is_open = self.kept.open.contains(id);
            format!(
                "<imageId>{id}</imageId><imageState>{state}</imageState><imageOwnerId>{account}</imageOwnerId>\
                 <isPublic>{is_open}</isPublic>\
                 <architecture>x86_64</architecture><rootDeviceName>{ROOT}</rootDeviceName>\
                 <platformDetails>{system}</platformDetails><usageOperation>{operation}</usageOperation>\
                 <creationDate>{at}</creationDate>{}{tags}",
                list("blockDeviceMapping", disk)
            )
        };
        let name = if start == "ami-" {
            "imagesSet"
        } else {
            "snapshotSet"
        };
        Ok(said(asked, &list(name, found.iter().map(describe))))
    }
}
