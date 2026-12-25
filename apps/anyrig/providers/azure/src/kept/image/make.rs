//! Making a snapshot or an image of a server that runs.

use anyrig_provider_contract::{Failure, FailureKind, Kept, KeptKind, Label};
use serde_json::{Value, json};

use super::{API, LONGEST, PART, PAUSE, Place};
use crate::{
    call::Caller,
    group::{DISKS_API, GROUPS_API, Id, Own, region, tags},
    refused::Refused,
    value::{needed, text},
};

impl Caller {
    /// Makes one thing and waits until Azure is done with it.
    async fn make(&self, path: &str, api: &str, body: &Value) -> Result<Value, Failure> {
        let what = "keep the server's disk";
        self.change("PUT", &format!("{path}?{api}"), Some(body), what)
            .await?;
        let begun = self.clock.now();
        while self.clock.now().duration_since(begun) < LONGEST {
            let found = self.kept_thing(path, api).await?;
            let state = found
                .as_ref()
                .and_then(|found| text(found, "properties/provisioningState"));
            match (state, found.as_ref()) {
                (Some("Succeeded"), Some(found)) => return Ok(found.clone()),
                (Some(state @ ("Failed" | "Canceled")), _) => {
                    let why = format!("Azure did not {what}: its work ended as {state}");
                    return Err(Failure::new(FailureKind::Unsupported, why)
                        .with_fix("Look at the group in the Azure portal, then try again"));
                }
                _ => self.clock.sleep(PAUSE).await,
            }
        }
        let why = format!("Azure did not {what} within eight minutes");
        Err(Failure::new(FailureKind::NoAnswer, why))
    }

    pub(super) async fn keep_disk(
        &self,
        id: &Id,
        kind: KeptKind,
        label: &Label,
    ) -> Result<Kept, Failure> {
        let (server, disk) = tokio::try_join!(self.exactly(id), self.own(&id.tag, Own::Disk))?;
        let (Some(server), Some(disk)) = (server, disk) else {
            let why = "The server or its disk is not there any more, so nothing can be kept of it";
            return Err(Failure::new(FailureKind::Unsupported, why)
                .with_fix("Name a server that runs: anyrig ps"));
        };
        let place = Place {
            kind,
            region: region(&server.region)?.to_owned(),
            tag: label.tag.clone(),
        };
        let mut all_tags = tags(
            &label.tag,
            &label.name,
            label.project.as_deref(),
            label.until,
        );
        if let Some(all) = all_tags.as_object_mut() {
            all.remove(crate::group::STATE);
        }
        self.images_place(&place.region).await?;
        let source = needed(&disk, "id", "show the server's disk")?;
        let mut copy_tags = all_tags.clone();
        if let Some(all) = copy_tags
            .as_object_mut()
            .filter(|_| kind == KeptKind::Image)
        {
            all.insert(PART.to_owned(), json!("image"));
        }
        // A copy of its own, so that the server goes on running and can end at any time.
        let body = json!({
            "location": place.region,
            "tags": copy_tags,
            "properties": {
                "incremental": true,
                "creationData": { "createOption": "Copy", "sourceResourceId": source },
            },
        });
        let snapshot = self.make(&self.snapshot(&place), DISKS_API, &body).await;
        let made = match (snapshot, kind) {
            (Ok(snapshot), KeptKind::Snapshot) => return Ok(self.read_snapshot(&place, &snapshot)),
            (Ok(snapshot), KeptKind::Image) => {
                self.make_image(&place, &disk, &all_tags, &snapshot).await
            }
            (Err(why), _) => Err(why),
        };
        match made {
            Ok(kept) => Ok(kept),
            Err(why) => self.take_back(&place, why).await,
        }
    }

    /// The group for all that is kept in this region. It holds no server and is never deleted here.
    async fn images_place(&self, region: &str) -> Result<(), Refused> {
        let path = format!("{}?{GROUPS_API}", self.images_group(region));
        let what = "make the group for images";
        match self.get(&path, what).await {
            Ok(_) => return Ok(()),
            Err(no) if no.is_missing(crate::group::NO_GROUP) => {}
            Err(other) => return Err(other),
        }
        let body = json!({ "location": region, "tags": { "anyrig-keeps": "images" } });
        self.change("PUT", &path, Some(&body), what).await.map(drop)
    }

    async fn make_image(
        &self,
        place: &Place,
        disk: &Value,
        tags: &Value,
        snapshot: &Value,
    ) -> Result<Kept, Failure> {
        let what = "show the server's disk";
        let gallery = json!({ "location": place.region, "properties": {} });
        self.make(&self.gallery(&place.region), API, &gallery)
            .await?;
        let arch = text(disk, "properties/supportedCapabilities/architecture").unwrap_or("x64");
        let is_trusted =
            text(disk, "properties/securityProfile/securityType") == Some("TrustedLaunch");
        let mut features = Vec::new();
        if is_trusted {
            features.push(json!({ "name": "SecurityType", "value": "TrustedLaunchSupported" }));
        }
        let definition = json!({
            "location": place.region,
            "tags": tags,
            "properties": {
                "osType": "Linux",
                // Each server gets its own user, key and host key at its first boot.
                "osState": "Generalized",
                "architecture": arch,
                "hyperVGeneration": needed(disk, "properties/hyperVGeneration", what)?,
                "identifier": { "publisher": "anyrig", "offer": "servers", "sku": place.tag.as_str() },
                "features": features,
            },
        });
        self.make(&self.definition(place), API, &definition).await?;
        let version = json!({
            "location": place.region,
            "tags": tags,
            "properties": {
                "publishingProfile": { "targetRegions": [{
                    "name": place.region,
                    "regionalReplicaCount": 1,
                    "storageAccountType": "Standard_LRS",
                }] },
                "storageProfile": { "osDiskImage": { "source": { "id": self.snapshot(place) } } },
            },
        });
        // Azure copies the disk for many minutes. The list says when a server can start from it.
        let path = format!("{}?{API}", self.version(place));
        let said = self
            .change("PUT", &path, Some(&version), "make the image")
            .await?;
        Ok(self.read_image(place, Some(&said.body), Some(snapshot), None))
    }

    /// Deletes what a failed copy has left. What cannot be deleted is there and bills, so it comes back as one that
    /// failed, and only when nobody can say what is there does nothing come back.
    async fn take_back(&self, place: &Place, why: Failure) -> Result<Kept, Failure> {
        let image = place.as_kind(KeptKind::Image);
        let parts = [place.as_kind(KeptKind::Snapshot).text()];
        let no = match self.delete_thing(&image, &parts).await {
            // Only what was seen here is known to be gone. The rest of a lost request may still be coming.
            Ok(()) if why.may_have_happened() && self.has_seen_leaving(&place.tag) => {
                let what = format!("{}. What it had made was deleted", why.message);
                return Err(Failure::new(FailureKind::Unsupported, what).with_fix("Try again"));
            }
            Ok(()) => return Err(why),
            Err(no) => no,
        };
        let there = self.kept_here(&place.region).await;
        let left = there.ok().and_then(|all| {
            let mut all = all.into_iter();
            all.find(|one| one.tag.as_ref() == Some(&place.tag))
        });
        left.map(|kept| Kept {
            is_ready: false,
            has_failed: true,
            ..kept
        })
        .ok_or_else(|| {
            let what = format!(
                "{}. A part of it may be left and cost money: {no}",
                why.message
            );
            Failure::new(FailureKind::NoAnswer, what)
        })
    }
}
