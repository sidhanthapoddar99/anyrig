//! The proof that Google ends a server, and that it is the one that was asked for.

use anyrig_provider_contract::{Failure, FailureKind};
use anyrig_types::server::Capacity;
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

use crate::{
    call::{Again, Caller, refused::Refused, words::is_name},
    server::{Id, Instance, labels},
};

/// How often a server is asked for its end after it runs, and the time between.
const PROOFS: u32 = 3;
const PAUSE: SignedDuration = SignedDuration::from_secs(5);
/// How often the labels are written again when somebody else wrote them in between.
const WRITES: u32 = 3;
/// How much older than its server a new disk can look. Google writes both times down by itself.
const APART: SignedDuration = SignedDuration::from_mins(1);

/// What an instance says about its own end.
enum Proof {
    Ends(Timestamp),
    /// Everything is right, and only Google's own time is missing. It comes a moment after the server runs.
    NotYet,
    None,
}

impl Instance {
    /// Every one of these must hold. Google's time alone is not enough, because it says nothing of whether the
    /// server is deleted then or only stopped, with a disk that bills on.
    fn proof(&self) -> Proof {
        let set = &self.scheduling;
        let own_disk_goes_too = match self.disks.as_slice() {
            [only] => only.boot && only.auto_delete,
            _ => false,
        };
        let is_right = self.status == "RUNNING"
            && set.instance_termination_action.as_deref() == Some("DELETE")
            // A stop and a new start would give the server its full time again.
            && set.max_run_duration.is_none()
            && !self.deletion_protection
            && own_disk_goes_too;
        let Some(set) = set.termination_time.filter(|_| is_right) else {
            return Proof::None;
        };
        match self.resource_status.scheduling.termination_timestamp {
            Some(kept) if kept.as_second() == set.as_second() => Proof::Ends(kept),
            Some(_) => Proof::None,
            None => Proof::NotYet,
        }
    }

    /// Why this is not the server that the start asked for. Its own labels say what that was.
    fn is_another(&self) -> Option<String> {
        let asked = self.labels.get(labels::CAPACITY).map(String::as_str);
        let model = self.scheduling.provisioning_model.as_deref();
        let made = match model {
            Some("SPOT") => Some(labels::word_of(Capacity::Spot)),
            Some("STANDARD") => Some(labels::word_of(Capacity::OnDemand)),
            _ => None,
        };
        if made.is_some() && made == asked {
            return None;
        }
        Some(format!(
            "Google says that the server {} is {}, and its start asked for {}",
            self.name,
            made.or(model).unwrap_or("of no known kind"),
            asked.unwrap_or("something that is not known any more")
        ))
    }
}

impl Caller {
    /// When Google will delete this server, in Google's own words. It is refused with the reason when it is not
    /// the server that was asked for.
    pub(crate) async fn prove_end(&self, id: Id<'_>) -> Result<Option<Timestamp>, Refused> {
        for look in 0..PROOFS {
            let Some(server) = self.server(id).await? else {
                return Ok(None);
            };
            match server.proof() {
                Proof::Ends(at) => {
                    self.is_as_asked(id, &server).await?;
                    return Ok(Some(at));
                }
                Proof::None => return Ok(None),
                Proof::NotYet if look + 1 < PROOFS => self.clock.sleep(PAUSE).await,
                Proof::NotYet => {}
            }
        }
        Ok(None)
    }

    /// A server of the other kind than the one that was asked for has another price. And Google takes an old disk of
    /// the same name instead of making one: the server would then boot from what somebody left there.
    async fn is_as_asked(&self, id: Id<'_>, server: &Instance) -> Result<(), Refused> {
        let refuse = |why: String| Err(Failure::new(FailureKind::Unsupported, why).into());
        if let Some(why) = server.is_another() {
            return refuse(why);
        }
        let disk = match server.own_disk().filter(|name| is_name(name)) {
            Some(name) => self.disk_named(id.zone, name).await?,
            None => None,
        };
        let is_new = disk.is_some_and(|disk| {
            let tag = labels::tag(&disk.labels);
            tag.is_some()
                && tag == labels::tag(&server.labels)
                && disk.creation_timestamp + APART >= server.creation_timestamp
        });
        if is_new {
            return Ok(());
        }
        refuse(format!(
            "Google does not show that the server {} has a new disk of its own",
            id.name
        ))
    }

    /// Google takes labels only as a whole, with the mark of what they were, so they are read first.
    pub(crate) async fn mark_proved(&self, id: Id<'_>) -> Result<(), Refused> {
        let right = "compute.instances.setLabels";
        let mut write = 0;
        loop {
            write += 1;
            let Some(server) = self.server(id).await? else {
                let why = format!("The server {} is not there any more", id.name);
                return Err(Failure::new(FailureKind::Unsupported, why).into());
            };
            if server.labels.get(labels::STATE).map(String::as_str) == Some(labels::PROVED) {
                return Ok(());
            }
            let mut all = server.labels.clone();
            all.insert(labels::STATE.to_owned(), labels::PROVED.to_owned());
            let body = json!({"labels": all, "labelFingerprint": server.label_fingerprint});
            let path = format!("{}/setLabels", id.path("instances"));
            let place = format!("zones/{}", id.zone);
            // Written twice with the same mark, the second one is refused and read again.
            let said = self.change("POST", &path, right, &body, Again::SameTwice);
            let said = match said.await {
                Ok(operation) => self.done(&place, operation, right).await,
                Err(no) => Err(no),
            };
            match said {
                Ok(_) => return Ok(()),
                Err(no) if no.status == 412 && write < WRITES => {}
                Err(no) => return Err(no),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn instance(change: &[(&str, Value)]) -> Instance {
        let mut instance = json!({
            "id": "1", "name": "a", "status": "RUNNING", "zone": "zones/us-central1-a",
            "machineType": "e2-small", "creationTimestamp": "2026-12-25T00:00:00.000-08:00",
            "disks": [{"boot": true, "autoDelete": true, "source": "zones/z/disks/a"}],
            "scheduling": {"provisioningModel": "STANDARD", "instanceTerminationAction": "DELETE",
                "terminationTime": "2026-12-25T20:00:00Z"},
            "resourceStatus": {"scheduling": {"terminationTimestamp": "2026-12-25T12:00:00.000-08:00"}},
        });
        for (place, value) in change {
            let (parent, key) = place.rsplit_once('/').expect("a place");
            let parent = instance.pointer_mut(parent).expect("the place is there");
            parent[key] = value.clone();
        }
        serde_json::from_value(instance).expect("an instance")
    }

    #[test]
    fn an_end_is_proved_only_when_nothing_speaks_against_it() {
        let end: Timestamp = "2026-12-25T20:00:00Z".parse().expect("a time");
        assert!(matches!(instance(&[]).proof(), Proof::Ends(at) if at == end));
        let disk = json!({"boot": true, "autoDelete": true, "source": "zones/z/disks/a"});
        for (place, value) in [
            ("/status", json!("TERMINATED")),
            ("/deletionProtection", json!(true)),
            ("/disks", json!([])),
            ("/disks", json!([disk, disk])),
            ("/disks", json!([{"boot": true, "autoDelete": false}])),
            ("/scheduling/instanceTerminationAction", json!("STOP")),
            ("/scheduling/instanceTerminationAction", Value::Null),
            ("/scheduling/terminationTime", Value::Null),
            ("/scheduling/terminationTime", json!("2026-12-25T21:00:00Z")),
            ("/scheduling/maxRunDuration", json!({"seconds": "60"})),
        ] {
            let proof = instance(&[(place, value.clone())]).proof();
            assert!(matches!(proof, Proof::None), "{place} {value}");
        }
        let without = instance(&[("/resourceStatus/scheduling", json!({}))]);
        assert!(matches!(without.proof(), Proof::NotYet));
    }
}
