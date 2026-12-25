//! Making an image or a snapshot of a server that goes on running.

use anyrig_provider_contract::{Failure, FailureKind, Kept, KeptKind, Label};
use jiff::SignedDuration;

use super::One;
use crate::{
    call::{Again, Caller, Params, param},
    refused::{Refused, nothing_made},
    server::{Id, Known, Server, is_id},
    tags, xml,
};

/// How often AWS is asked for something new until it shows it whole, and the time between.
const LOOKS: u32 = 20;
const PAUSE: SignedDuration = SignedDuration::from_secs(3);
/// AWS's word for a name that an image has already.
const TAKEN: &str = "InvalidAMIName.Duplicate";

impl Caller {
    /// AWS has no token against a second image, so the tag of the record stands for one: what already has it is given
    /// back, and nothing is made a second time.
    pub(super) async fn keep(
        &self,
        server: &str,
        kind: KeptKind,
        label: &Label,
    ) -> Result<Kept, Failure> {
        let id = Id::read(server)?;
        if let Some(there) = self
            .with_tag(id.region, kind, label)
            .await
            .map_err(nothing_made)?
        {
            return whole(there, id.region);
        }
        let server = match self.server(id).await.map_err(nothing_made)? {
            Known::Server(server) if server.is_there() => *server,
            _ => {
                let why = format!("{} does not run any more", id.instance);
                return Err(Failure::new(FailureKind::Unsupported, why));
            }
        };
        let made = match kind {
            KeptKind::Image => self.make_image(id, &server, label).await,
            KeptKind::Snapshot => self.make_snapshot(id, &server, label).await,
        };
        let made = match made {
            Ok(made) => made,
            // It may be there. Whether it is, only its tag can say. The name has the record in it, so one that is
            // taken comes from an earlier try.
            Err(lost) if lost.failure.may_have_happened() || lost.code == TAKEN => {
                let found = self.wait_for_tag(id.region, kind, label).await;
                let lost = Failure::new(FailureKind::NoAnswer, lost.failure.message);
                return found.map_or(Err(lost), |one| whole(one, id.region));
            }
            Err(no) => return Err(no.into()),
        };
        let mut last = None;
        for look in 0..LOOKS {
            if look > 0 {
                self.clock.sleep(PAUSE).await;
            }
            if let Ok((Some(one), _)) = self.one(id.region, kind, &made).await {
                let is_whole = kind == KeptKind::Snapshot || !one.snapshots.is_empty();
                let is_over = is_whole || one.has_failed();
                last = Some(one);
                if is_over {
                    break;
                }
            }
        }
        let Some(one) = last else {
            // AWS said its ID and does not show it. It bills all the same, so its ID is what counts.
            let why = format!("AWS made {made} in {} and does not show it yet", id.region);
            return Err(Failure::new(FailureKind::NoAnswer, why));
        };
        whole(one, id.region)
    }

    /// Without a restart, because work runs on the server. So it holds what was written to the disk by now, as after
    /// a power cut, and whoever asks for it lets the server write out everything before. Disks that somebody
    /// attached later stay out, because nobody agreed to keep them.
    async fn make_image(
        &self,
        id: Id<'_>,
        server: &Server,
        label: &Label,
    ) -> Result<String, Refused> {
        // Without it nobody could tell its own disk from the others, and the image would be without any.
        let own = server.own_disk().ok_or_else(|| not_shown(id))?;
        let mut params = vec![
            param("InstanceId", id.instance),
            param("Name", image_name(label)),
            param("Description", tags::value(&label.name)),
            param("NoReboot", "true"),
        ];
        let others = server.disks.iter().filter(|disk| disk.id != own.id);
        for (i, disk) in (1..).zip(others) {
            let name = |field: &str| format!("BlockDeviceMapping.{i}.{field}");
            params.push(param(name("DeviceName"), &disk.device));
            params.push(param(name("NoDevice"), ""));
        }
        params.extend(tagged(&["image", "snapshot"], label));
        let said = self
            .ec2(id.region, "CreateImage", &params, Again::WhenTooMany)
            .await?;
        said.read(|root| {
            let id = xml::needed(root, "imageId")?;
            let id = is_id(id, "ami-").then(|| id.to_owned());
            id.ok_or_else(|| "it names no image".to_owned())
        })
    }

    async fn make_snapshot(
        &self,
        id: Id<'_>,
        server: &Server,
        label: &Label,
    ) -> Result<String, Refused> {
        let disk = server.own_disk().ok_or_else(|| not_shown(id))?;
        let mut params = vec![
            param("VolumeId", &disk.id),
            param("Description", tags::value(&label.name)),
        ];
        params.extend(tagged(&["snapshot"], label));
        let said = self
            .ec2(id.region, "CreateSnapshot", &params, Again::WhenTooMany)
            .await?;
        said.read(|root| {
            let id = xml::needed(root, "snapshotId")?;
            let id = is_id(id, "snap-").then(|| id.to_owned());
            id.ok_or_else(|| "it names no snapshot".to_owned())
        })
    }

    async fn wait_for_tag(&self, region: &str, kind: KeptKind, label: &Label) -> Option<One> {
        for look in 0..LOOKS {
            if look > 0 {
                self.clock.sleep(PAUSE).await;
            }
            if let Ok(Some(one)) = self.with_tag(region, kind, label).await {
                return Some(one);
            }
        }
        None
    }

    /// What this account keeps under the record of this label. Two with one record are more than anybody asked for,
    /// and then a person has to look.
    async fn with_tag(
        &self,
        region: &str,
        kind: KeptKind,
        label: &Label,
    ) -> Result<Option<One>, Refused> {
        let mut found = self.with_record(region, kind, label.tag.as_str()).await?;
        if found.len() > 1 {
            let ids: Vec<_> = found.iter().map(|one| one.id.as_str()).collect();
            let why = format!("AWS keeps {} for one record in {region}", ids.join(" and "));
            return Err(Failure::new(FailureKind::NoAnswer, why).into());
        }
        Ok(found.pop())
    }
}

fn not_shown(id: Id<'_>) -> Failure {
    let why = format!(
        "AWS does not show the disk of {}, so nothing was kept",
        id.instance
    );
    Failure::new(FailureKind::Unsupported, why).with_fix("Try again in a minute")
}

/// It is there, but one that AWS gave up is of no use, and may still bill.
fn whole(one: One, region: &str) -> Result<Kept, Failure> {
    if one.has_failed() {
        let why = format!(
            "AWS could not finish {} in {region}: it is {}",
            one.id, one.state
        );
        let fix = "Delete it, because it may bill, and then try again";
        return Err(Failure::new(FailureKind::NoAnswer, why).with_fix(fix));
    }
    Ok(one.kept(region))
}

fn tagged(things: &[&str], label: &Label) -> Params {
    let mut params = Vec::new();
    for (i, thing) in (1..).zip(things) {
        let name = |field: String| format!("TagSpecification.{i}.{field}");
        params.push(param(name("ResourceType".to_owned()), *thing));
        for (j, (key, value)) in (1..).zip(tags::of_kept(label)) {
            params.push(param(name(format!("Tag.{j}.Key")), key));
            params.push(param(name(format!("Tag.{j}.Value")), value));
        }
    }
    params
}

/// AWS takes 3 to 128 letters, and each name once for an account and a region. The record makes it the only one.
fn image_name(label: &Label) -> String {
    let may_stand = |c: char| c.is_ascii_alphanumeric() || "()[] ./-'@_".contains(c);
    let letter = |c| if may_stand(c) { c } else { '_' };
    let name: String = label.name.trim().chars().map(letter).take(60).collect();
    format!("anyrig/{name}/{}", label.tag.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_an_image_has_only_what_aws_takes() {
        let label = Label {
            tag: anyrig_types::id::RecordId::from_parts(1, [7; 10]),
            name: format!("größe:{}", "x".repeat(200)),
            project: None,
            until: None,
        };
        let name = image_name(&label);
        assert!(name.starts_with("anyrig/gr__e_xxx"), "{name}");
        assert!(
            name.ends_with(label.tag.as_str()) && name.len() <= 128,
            "{name}"
        );
    }
}
