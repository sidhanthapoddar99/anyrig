//! Ending a server, and being certain that it is gone.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};

use crate::{
    call::{Again, Caller, param},
    login::word,
    refused::Refused,
    server::{Id, Known, Volume},
    xml,
};

/// For this long after a start, "there is no such server" may be said of one that runs. AWS says no number, and
/// names seconds and minutes. It shows an ended server for about an hour, so nothing hangs on a shorter one.
const HIDES: SignedDuration = SignedDuration::from_hours(1);

/// How often a disk that stays is asked for until its server has let go of it, and the time between.
const LOOKS: u32 = 24;
const PAUSE: SignedDuration = SignedDuration::from_secs(5);

impl Caller {
    /// Whether AWS ends this server when it turns itself off, together with these disks.
    pub(crate) async fn ends_when_off(
        &self,
        id: Id<'_>,
        parts: &[String],
    ) -> Result<bool, Refused> {
        let params = vec![
            param("InstanceId", id.instance),
            param("Attribute", "instanceInitiatedShutdownBehavior"),
        ];
        let action = "DescribeInstanceAttribute";
        let said = match self.ec2(id.region, action, &params, Again::WhenBusy).await {
            Ok(said) => said,
            Err(no) if &*no.code == "InvalidInstanceID.NotFound" => return Ok(false),
            Err(other) => return Err(other),
        };
        let (about, when_off) = said.read(|root| {
            let when_off = xml::needed(root, "instanceInitiatedShutdownBehavior/value")?;
            Ok((
                xml::needed(root, "instanceId")?.to_owned(),
                when_off.to_owned(),
            ))
        })?;
        if about != id.instance || when_off != "terminate" || parts.is_empty() {
            return Ok(false);
        }
        let Known::Server(server) = self.server(id).await? else {
            return Ok(false);
        };
        let goes_too = |part: &String| {
            server
                .disks
                .iter()
                .any(|disk| disk.id == *part && disk.goes_too)
        };
        Ok(parts.iter().all(goes_too))
    }

    /// The server is ended before anything is looked at, so that no question can hold that up.
    pub(crate) async fn end(&self, id: Id<'_>, parts: &[String]) -> Result<(), Failure> {
        let params = vec![param("InstanceId.1", id.instance)];
        match self
            .ec2(id.region, "TerminateInstances", &params, Again::WhenBusy)
            .await
        {
            Ok(said) => {
                // The answer names the server that is being ended.
                let ended = said.read(|root| {
                    let all = xml::items(root, "instancesSet")?;
                    let ids = all
                        .iter()
                        .map(|one| xml::needed(*one, "instanceId").map(str::to_owned));
                    ids.collect::<Result<Vec<_>, _>>()
                })?;
                if ended != [id.instance] {
                    let why = format!(
                        "AWS was asked to end {}, and says that it ends {ended:?}",
                        id.instance
                    );
                    return Err(Failure::new(FailureKind::NoAnswer, why));
                }
            }
            Err(no) if &*no.code == "InvalidInstanceID.NotFound" => {}
            Err(other) => return Err(other.into()),
        }
        self.delete_what_stays(id.region, parts).await
    }

    /// Deletes the disks that do not go with their server. That is every one of these when the server ended
    /// without them, and usually none.
    async fn delete_what_stays(&self, region: &str, parts: &[String]) -> Result<(), Failure> {
        for look in 0..LOOKS {
            let left = self.volumes(region, parts).await?;
            for disk in left.iter().filter(|disk| disk.status == "available") {
                let params = vec![param("VolumeId", &disk.id)];
                match self
                    .ec2(region, "DeleteVolume", &params, Again::WhenBusy)
                    .await
                {
                    Ok(_) => {}
                    Err(no) if &*no.code == "InvalidVolume.NotFound" => {}
                    Err(no) => return Err(self.disk_stays(region, disk, &no.failure)),
                }
            }
            let Some(held) = left
                .iter()
                .find(|disk| disk.stays && disk.status == "in-use")
            else {
                break;
            };
            if look + 1 == LOOKS {
                let why = Failure::new(FailureKind::NoAnswer, "its server still holds it");
                return Err(self.disk_stays(region, held, &why));
            }
            self.clock.sleep(PAUSE).await;
        }
        Ok(())
    }

    fn disk_stays(&self, region: &str, disk: &Volume, why: &Failure) -> Failure {
        let message = format!(
            "Disk {} in {region} is left and costs money: {why}",
            disk.id
        );
        Failure::new(why.kind, message).with_fix(format!(
            "Try again, or delete it: aws ec2 delete-volume --volume-id {} --region {} --profile {}",
            disk.id,
            word(region),
            word(&self.login.profile)
        ))
    }

    /// Only AWS's own word counts: that it has ended this server, or, long after the start, that it knows none
    /// with this ID. The disks are asked for by their own IDs.
    pub(crate) async fn is_gone(
        &self,
        id: Id<'_>,
        parts: &[String],
        since: Timestamp,
    ) -> Result<bool, Refused> {
        let is_over = match self.server(id).await? {
            Known::Server(server) => server.state == "terminated",
            Known::Nothing(now) => now.is_some_and(|now| now.duration_since(since) > HIDES),
        };
        Ok(is_over && self.volumes(id.region, parts).await?.is_empty())
    }
}
