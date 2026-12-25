//! The document that describes one server to the network. It is made here and nowhere else, and it asks nobody.

use anyrig_provider_contract::Keys;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};

use crate::offer::{
    price::COIN,
    types::{GIB, Rig},
};

/// The region for "wherever a provider bids", and the usual one, because each real one has only a few.
pub(crate) const ANYWHERE: &str = "anywhere";
/// The attribute by which a provider says where it stands.
pub(crate) const REGION: &str = "location-region";
/// Akash's own auditor. Everybody can offer a machine there, so only providers that it signed may bid.
pub(crate) const AUDITOR: &str = "akash1365yvmc4s7awdyj3n2sav7xfx76adc6dnmlx63";
/// Akash's own small Ubuntu with sshd in it. By its digest, because the same tag can be another image tomorrow,
/// and it runs with the keys of this server.
const IMAGE: &str = "ghcr.io/akash-network/ubuntu-2404-ssh@sha256:73b6c2443d906a1cc8da556a7ab3c9d1973234c41b07b69aa15e6cb9f10b7227";
/// The service, the profile and the placement all have this name.
pub(crate) const RIG: &str = "rig";
pub(crate) const SSH: u16 = 22;
/// The value under this name is sealed by the Console, and no answer gives it back.
pub(crate) const SEALED: &str = "ANYRIG_HOST_KEY";
const LOGIN: &str = "ANYRIG_LOGIN_KEY";
const BOOT: &str = include_str!("boot.sh");

/// One container on one machine of one provider, for at most `amount` coins a block.
///
/// The script holds no key, because its text can be read on the account. The keys are variables, of which the
/// private one is sealed. The disk is the one that goes with the container, so nothing bills after it.
pub(crate) fn definition(rig: &Rig, region: &str, amount: u64, keys: &Keys) -> Value {
    let mut resources = json!({
        "cpu": { "units": rig.size.cpus },
        "memory": { "size": format!("{}Gi", rig.size.memory_gib) },
        "storage": [{ "size": format!("{}Gi", rig.size.disk_gib) }],
    });
    if let Some((count, gpu)) = &rig.gpus {
        let card = json!({ "model": gpu.model, "ram": format!("{}Gi", gpu.memory_gib) });
        resources["gpu"] =
            json!({ "units": count, "attributes": { "vendor": { "nvidia": [card] } } });
    }
    let mut placement = Map::new();
    if region != ANYWHERE {
        placement.insert("attributes".to_owned(), json!({ REGION: region }));
    }
    placement.insert("signedBy".to_owned(), json!({ "anyOf": [AUDITOR] }));
    placement.insert(
        "pricing".to_owned(),
        json!({ RIG: { "denom": COIN, "amount": amount } }),
    );
    json!({
        "version": "2.0",
        "services": { RIG: {
            "image": IMAGE,
            "command": ["/bin/sh", "-c"],
            "args": [BOOT],
            "env": [
                format!("{LOGIN}={}", keys.login),
                format!("{SEALED}={}", STANDARD.encode(&keys.host)),
            ],
            "expose": [{ "port": SSH, "as": SSH, "proto": "tcp", "to": [{ "global": true }] }],
        } },
        "profiles": {
            "compute": { RIG: { "resources": resources } },
            "placement": { RIG: placement },
        },
        // A second copy would be a second server that nobody sees.
        "deployment": { RIG: { RIG: { "profile": RIG, "count": 1 } } },
    })
}

/// The same machine as a question who would bid for it. `by_memory` names the GPU with its memory.
pub(crate) fn screening(rig: &Rig, region: &str, amount: u64, by_memory: bool) -> Value {
    let gpu = rig.gpus.as_ref().map_or_else(
        || json!({ "units": { "val": "0" } }),
        |(count, gpu)| {
            let mut key = format!("vendor/nvidia/model/{}", gpu.model);
            if by_memory {
                key.push_str(&format!("/ram/{}Gi", gpu.memory_gib));
            }
            json!({
                "units": { "val": count.to_string() },
                "attributes": [{ "key": key, "value": "true" }],
            })
        },
    );
    let bytes = |gib: u32| json!({ "val": (u64::from(gib) * GIB).to_string() });
    let attributes = match region {
        ANYWHERE => json!([]),
        _ => json!([{ "key": REGION, "value": region }]),
    };
    json!({
        // It only cuts the days of a list that is not read here, so it is not the person's own.
        "timezone": "America/Chicago",
        "requirements": { "signedBy": { "anyOf": [AUDITOR] }, "attributes": attributes },
        "resources": [{
            "resource": {
                "id": 1,
                "cpu": { "units": { "val": (u64::from(rig.size.cpus) * 1000).to_string() } },
                "memory": { "quantity": bytes(rig.size.memory_gib) },
                "gpu": gpu,
                "storage": [{ "name": "default", "quantity": bytes(rig.size.disk_gib) }],
            },
            "count": 1,
            "price": { "denom": COIN, "amount": amount.to_string() },
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_holds_the_limit_and_shows_the_private_key_only_where_it_is_sealed() {
        let keys = Keys {
            login: "ssh-ed25519 AAAA anyrig-rec_1".to_owned(),
            host: "-----BEGIN KEY-----\nsecret\n-----END KEY-----\n".to_owned(),
        };
        let rig = Rig::read("rtx4090-24g.1").expect("a type");
        let made = definition(&rig, "eu-central", 939, &keys);
        let placement = &made["profiles"]["placement"][RIG];
        assert_eq!(
            placement["pricing"][RIG],
            json!({ "denom": "uact", "amount": 939 })
        );
        assert_eq!(
            placement["attributes"],
            json!({ "location-region": "eu-central" })
        );
        assert_eq!(placement["signedBy"]["anyOf"], json!([AUDITOR]));
        assert_eq!(made["deployment"][RIG][RIG]["count"], 1);
        let service = &made["services"][RIG];
        assert!(
            service["image"]
                .as_str()
                .expect("an image")
                .contains("@sha256:")
        );
        let sealed = format!("{SEALED}={}", STANDARD.encode(&keys.host));
        assert_eq!(service["env"][1], sealed);
        assert_eq!(
            made.to_string()
                .matches(&STANDARD.encode(&keys.host))
                .count(),
            1
        );
        assert!(!BOOT.contains("$("));
        let card = &made["profiles"]["compute"][RIG]["resources"]["gpu"];
        assert_eq!(card["attributes"]["vendor"]["nvidia"][0]["ram"], "24Gi");

        let plain = definition(&Rig::cpu(2), ANYWHERE, 100, &keys);
        assert_eq!(plain["profiles"]["placement"][RIG].get("attributes"), None);
        assert_eq!(
            plain["profiles"]["compute"][RIG]["resources"].get("gpu"),
            None
        );
    }
}
