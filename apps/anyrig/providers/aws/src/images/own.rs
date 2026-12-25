//! Starting from an image that this account keeps, in place of Ubuntu's own.

use anyrig_provider_contract::{Failure, FailureKind, KeptKind};
use anyrig_types::id::RecordId;

use super::{KeptId, PLAIN};
use crate::{
    call::{Caller, known},
    refused::{Refused, unreadable},
    start::Image,
};

impl Caller {
    /// An image that anyrig made in this account, ready to start from, that fits this kind of processor and costs no
    /// more than the plain Linux in the price.
    pub(crate) async fn own_image(
        &self,
        region: &str,
        id: &str,
        arch: &str,
    ) -> Result<Image, Refused> {
        let kept = KeptId::read(id)?;
        let refuse = |kind, why: String| Err(Failure::new(kind, why).into());
        if kept.kind != KeptKind::Image {
            let why = format!("{id} is a snapshot, and AWS starts a server only from an image");
            return refuse(FailureKind::Unsupported, why);
        }
        // Of another one nobody here knows what is in it.
        let Some(record) = kept.record else {
            let why = format!("{id} is no image that anyrig made");
            let fix = "Make an image of a server with anyrig, and start from that";
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix(fix)
                .into());
        };
        if kept.region != known(region)? {
            let why = format!(
                "The image {} is in {}, and not in {region}",
                kept.id, kept.region
            );
            return refuse(FailureKind::WrongRegion, why);
        }
        let asked = self.one(region, KeptKind::Image, kept.id);
        let (account, (image, _)) = tokio::try_join!(self.account(), asked)?;
        let Some(image) = image else {
            let why = format!("AWS has no image {} in {region}", kept.id);
            return refuse(FailureKind::NotSetUp, why);
        };
        // An image of a stranger can hold anything, and its name can be that of an own one.
        if image.owner != account {
            let why = format!("The image {} belongs to another account", kept.id);
            return refuse(FailureKind::NotAllowed, why);
        }
        if image.tags.kept().as_ref().map(RecordId::as_str) != Some(record) {
            let why = format!("The image {} has not the tag of its record", kept.id);
            return refuse(FailureKind::NotAllowed, why);
        }
        // Everybody could have read what was on that server's disk.
        if image.is_public == Some(true) {
            let why = format!("Every account at AWS can use the image {}", kept.id);
            let fix = "Take that permission off the image in AWS's console, then try again";
            return Err(Failure::new(FailureKind::NotAllowed, why)
                .with_fix(fix)
                .into());
        }
        if !image.is_ready() {
            let why = format!(
                "The image {} is not ready: AWS says {}",
                kept.id, image.state
            );
            return refuse(FailureKind::NotSetUp, why);
        }
        // The fee of a system or of a product comes on top of every hour, and the price would not show it.
        if image.billed_as != PLAIN {
            let why = format!(
                "AWS bills a server from the image {} as {}, and anyrig knows only the price of {PLAIN}",
                kept.id, image.billed_as
            );
            let fix = "Make an image of a server with plain Ubuntu, and start from that";
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix(fix)
                .into());
        }
        let its = match image.arch.as_deref() {
            Some("x86_64") => "amd64",
            other => other.unwrap_or("not known"),
        };
        if its != arch {
            let why = format!(
                "The image {} is for {its}, and the type runs {arch}",
                kept.id
            );
            return refuse(FailureKind::Unsupported, why);
        }
        // Only the first disk is in the price and in the proof that all of a server is gone.
        if image.disks != 1 {
            let why = format!(
                "The image {} has {} disks, and not one",
                kept.id, image.disks
            );
            return refuse(FailureKind::Unsupported, why);
        }
        let (Some(root), Some(gib)) = (image.root, image.gib) else {
            let why = "it does not say which disk the image has";
            return Err(unreadable("DescribeImages", why));
        };
        Ok(Image {
            id: image.id,
            root,
            gib,
        })
    }
}
