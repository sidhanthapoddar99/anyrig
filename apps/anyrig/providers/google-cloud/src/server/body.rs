//! The one request that makes a server.

use anyrig_provider_contract::Order;
use anyrig_types::server::Capacity;
use serde_json::{Value, json};

use crate::{
    server::{
        labels::{self, google_name},
        start::Needed,
    },
    zones::network::{NETWORK, TAG},
};

/// The one request of a start. It holds no `serviceAccounts`, so nothing on the server can act in the project.
pub(crate) fn body(project: &str, zone: &str, order: &Order, needed: &Needed, boot: &str) -> Value {
    let name = google_name(&order.tag);
    let tag = order.tag.as_str();
    let kind = &needed.kind;
    let is_spot = order.capacity == Capacity::Spot;
    let mut scheduling = json!({
        "provisioningModel": if is_spot { "SPOT" } else { "STANDARD" },
        // After a broken host a stopped server would keep a disk that bills, and have no end.
        "automaticRestart": !is_spot,
        "onHostMaintenance": if is_spot || kind.gpu.is_some() { "TERMINATE" } else { "MIGRATE" },
        // One absolute time, that a new start does not move. Without the action Google would only stop it.
        "terminationTime": needed.end.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "instanceTerminationAction": "DELETE",
    });
    if is_spot {
        // The longest warning that Google gives. Without it there is none.
        scheduling["preemptionNoticeDuration"] = json!({"seconds": "120"});
    }
    let item = |key: &str, value: &str| json!({"key": key, "value": value});
    let mut metadata = vec![
        item("user-data", boot),
        item("enable-oslogin", "FALSE"),
        item("block-project-ssh-keys", "TRUE"),
        item(labels::NAME, &order.name),
    ];
    if let Some(project) = order.project.as_deref().filter(|name| !name.is_empty()) {
        metadata.push(item(labels::PROJECT, project));
    }
    if needed.source.asks_for_driver {
        metadata.push(item("install-nvidia-driver", "True"));
    }
    let mut disk = json!({
        "diskName": name,
        "diskSizeGb": needed.disk_gib.to_string(),
        "diskType": format!("zones/{zone}/diskTypes/pd-balanced"),
        "labels": {labels::SERVER: tag},
    });
    disk[needed.source.field] = json!(needed.source.address);
    let mut body = json!({
        "name": name,
        "machineType": format!("zones/{zone}/machineTypes/{}", kind.base()),
        "labels": {
            labels::SERVER: tag,
            labels::STATE: labels::PENDING,
            labels::CAPACITY: labels::word_of(order.capacity),
            labels::END: needed.end.as_second().to_string(),
        },
        "tags": {"items": [TAG]},
        "scheduling": scheduling,
        "disks": [{"boot": true, "autoDelete": true, "type": "PERSISTENT", "initializeParams": disk}],
        "networkInterfaces": [{
            "network": format!("global/networks/{NETWORK}"),
            "accessConfigs": [
                {"type": "ONE_TO_ONE_NAT", "name": "External NAT", "networkTier": "PREMIUM"}
            ],
        }],
        "metadata": {"items": metadata},
        "deletionProtection": false,
    });
    if let Some(gpu) = kind.gpu.as_ref().filter(|gpu| gpu.is_beside) {
        let name = format!(
            "projects/{project}/zones/{zone}/acceleratorTypes/{}",
            gpu.name
        );
        body["guestAccelerators"] =
            json!([{"acceleratorType": name, "acceleratorCount": gpu.count}]);
    }
    body
}

#[cfg(test)]
mod tests {
    use anyrig_provider_contract::{Keys, Wishes};

    use jiff::Timestamp;

    use super::*;
    use crate::{
        price::types::{Gpu, Type},
        server::image::Source,
    };

    fn order(capacity: Capacity) -> Order {
        Order {
            tag: "rec_0123456789abcdefghjkmnpqrs".parse().expect("an ID"),
            name: "My Job".to_owned(),
            project: None,
            server_type: "e2-small".to_owned(),
            region: "us-central1".to_owned(),
            capacity,
            end: Timestamp::from_second(1_800_000_000).expect("a time"),
            keys: Keys {
                login: "ssh-ed25519 AAAA".to_owned(),
                host: "the first key".to_owned(),
            },
            boot: "#cloud-config\n".to_owned(),
            wishes: Wishes::default(),
        }
    }

    fn needed(gpu: Option<Gpu>) -> Needed {
        Needed {
            kind: Type {
                name: "n1-standard-4+1xnvidia-tesla-t4".to_owned(),
                cpus: 4,
                memory_mib: 15_360,
                gpu,
                zones: vec!["us-central1-a".to_owned()],
            },
            zones: vec!["us-central1-a".to_owned()],
            source: Source {
                field: "sourceImage",
                address: "https://an/image".to_owned(),
                least_gib: 10,
                asks_for_driver: false,
            },
            disk_gib: 30,
            end: Timestamp::from_second(1_800_000_000).expect("a time"),
        }
    }

    #[test]
    fn no_start_is_without_its_end_and_a_disk_that_goes_with_it() {
        let gpu = Gpu {
            name: "nvidia-tesla-t4".to_owned(),
            count: 1,
            is_beside: true,
        };
        for (capacity, gpu, moves) in [
            (Capacity::OnDemand, None, "MIGRATE"),
            (Capacity::OnDemand, Some(gpu), "TERMINATE"),
            (Capacity::Spot, None, "TERMINATE"),
        ] {
            let body = body("p", "us-central1-a", &order(capacity), &needed(gpu), "boot");
            let set = &body["scheduling"];
            assert_eq!(set["terminationTime"], "2027-01-15T08:00:00Z");
            assert_eq!(set["instanceTerminationAction"], "DELETE");
            assert_eq!(set["onHostMaintenance"], moves);
            assert_eq!(body["labels"][labels::CAPACITY], labels::word_of(capacity));
            assert_eq!(set["automaticRestart"], capacity == Capacity::OnDemand);
            assert!(set.get("maxRunDuration").is_none());
            assert_eq!(body["disks"].as_array().map(Vec::len), Some(1));
            assert_eq!(body["disks"][0]["autoDelete"], true);
            assert!(body.get("serviceAccounts").is_none());
            assert_eq!(body["name"], "anyrig-0123456789abcdefghjkmnpqrs");
            assert_eq!(
                body["machineType"],
                "zones/us-central1-a/machineTypes/n1-standard-4"
            );
        }
    }
}
