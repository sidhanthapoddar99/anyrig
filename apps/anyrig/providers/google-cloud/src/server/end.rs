//! Ending a server and its disks.

use anyrig_provider_contract::{Failure, FailureKind};
use jiff::SignedDuration;
use serde_json::Value;

use crate::{
    call::{
        Again, Caller,
        refused::{Refused, failed},
        words::last,
    },
    server::{Disk, Id, Instance},
};

/// How often a disk that stays is asked for until its server has let go of it.
const LOOKS: u32 = 36;
const PAUSE: SignedDuration = SignedDuration::from_secs(5);
/// The status with which Google refuses a delete because of what the thing is doing right now.
const NOT_NOW: u16 = 400;
const DELETE: &str = "compute.instances.delete";

impl Instance {
    /// Whether nothing is at work on it. An unknown word is no such state.
    fn is_at_rest(&self) -> bool {
        matches!(self.status.as_str(), "RUNNING" | "TERMINATED" | "SUSPENDED")
    }
}

impl Caller {
    /// The server is ended before anything is looked at, so that no question can hold that up. It goes by its
    /// number, which is never used twice. No request ID goes with it, because to a repeated ID Google would give
    /// the old answer again, also one that failed.
    pub(crate) async fn end(&self, id: Id<'_>, parts: &[String]) -> Result<(), Failure> {
        self.own(id).await?;
        // A broken ID is refused before anything is ended, because its disk could not be deleted after.
        for part in parts {
            self.own(Id::read(part)?).await?;
        }
        let path = id.path("instances");
        let deleted = self.change("DELETE", &path, DELETE, &Value::Null, Again::SameTwice);
        let refused = match deleted.await {
            Ok(operation) => failed(DELETE, id.project, &operation),
            // The project answers, so this server is what is missing.
            Err(no) if no.is_missing() => {
                self.project().await?;
                None
            }
            Err(no) => Some(no),
        };
        if let Some(mut no) = refused {
            // Google takes no delete while something is at work on the server, and that can be the delete before
            // this one. So it is asked again.
            if no.status == NOT_NOW && !self.is_at_rest(id).await? {
                no.failure.kind = FailureKind::NoAnswer;
            }
            return Err(no.into());
        }
        // Most disks go with their server, and then there is nothing to wait for.
        let stays: Vec<String> = match self.server(id).await? {
            Some(server) => {
                let goes = |part: &&String| {
                    let name = Id::read(part).map(|disk| disk.name).unwrap_or_default();
                    server.disks.iter().any(|disk| {
                        disk.auto_delete && disk.source.as_deref().map(last) == Some(name)
                    })
                };
                parts.iter().filter(|part| !goes(part)).cloned().collect()
            }
            None => parts.to_vec(),
        };
        self.delete_loose(&stays).await
    }

    async fn is_at_rest(&self, id: Id<'_>) -> Result<bool, Refused> {
        let server = self.server(id).await?;
        Ok(server.is_some_and(|server| server.is_at_rest()))
    }

    /// Deletes these disks by their numbers, each as soon as no server holds it. A disk of the same name with
    /// another number is somebody else's and is never touched.
    pub(crate) async fn delete_loose(&self, disks: &[String]) -> Result<(), Failure> {
        for part in disks {
            let id = Id::read(part)?;
            for look in 1.. {
                let Some(disk) = self.disk(id).await? else {
                    break;
                };
                let wait = |why: &str| Failure::new(FailureKind::NoAnswer, why);
                let why = if !disk.users.is_empty() {
                    wait("its server still holds it")
                } else if disk.status.as_deref() == Some("DELETING") {
                    // It goes with its server, and Google takes no second delete for it.
                    wait("Google is still deleting it")
                } else {
                    match self.delete_disk(id, &disk).await {
                        Ok(()) => break,
                        Err(no) if no.status == NOT_NOW => no.failure,
                        Err(no) => return Err(stays(id, &no.failure)),
                    }
                };
                if look >= LOOKS {
                    return Err(stays(id, &why));
                }
                self.clock.sleep(PAUSE).await;
            }
        }
        Ok(())
    }

    async fn delete_disk(&self, id: Id<'_>, disk: &Disk) -> Result<(), Refused> {
        // Google documents only the name here. Its number was read in the line before this one, and Google
        // refuses to delete a disk that a server holds.
        let right = "compute.disks.delete";
        let path = format!(
            "projects/{}/zones/{}/disks/{}",
            id.project, id.zone, disk.name
        );
        let deleted = self.change("DELETE", &path, right, &Value::Null, Again::SameTwice);
        match deleted.await {
            Ok(operation) => {
                let place = format!("zones/{}", id.zone);
                self.done(&place, operation, right).await.map(drop)
            }
            Err(no) if no.is_missing() => Ok(()),
            Err(no) => Err(no),
        }
    }
}

fn stays(id: Id<'_>, why: &Failure) -> Failure {
    let message = format!(
        "Disk {} in {} is left and costs money: {why}",
        id.name, id.zone
    );
    Failure::new(why.kind, message).with_fix(format!(
        "Try again, or delete it: gcloud compute disks delete {} --zone={} --project={}",
        id.name, id.zone, id.project
    ))
}
