//! Which hosts are taken. The machines belong to strangers, so one that nobody has tested, that fails often or
//! that hides a cost never stands in a list. It is one floor for every search, and nothing below it can be asked
//! for.

use anyrig_types::money::Usd;
use jiff::SignedDuration;
use serde_json::{Map, Value, json};

use crate::money;

/// Every new machine starts at 0.60, and many cheap ones that were tested are above 0.99.
const RELIABLE: f64 = 0.98;
/// Dollars for a GB, in or out. The owner sets that price, and no cap of anyrig counts the traffic.
const TRAFFIC: f64 = 0.06;
/// How much longer than the rental itself its owner has to leave the machine there.
pub(crate) const SPARE: SignedDuration = SignedDuration::from_hours(1);
/// What `hosting_type` is for a certified data center.
const DATA_CENTER: u64 = 1;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Floor {
    pub(crate) only_data_centers: bool,
}

impl Floor {
    /// The same rules as a search takes them.
    pub(crate) fn filters(self, lasts: SignedDuration) -> Map<String, Value> {
        let mut all = Map::new();
        let mut add = |name: &str, rule: Value| all.insert(name.to_owned(), rule);
        add("rentable", json!({ "eq": true }));
        add("rented", json!({ "eq": false }));
        add("external", json!({ "eq": false }));
        add("verified", json!({ "eq": true }));
        add("reliability", json!({ "gte": RELIABLE }));
        add("direct_port_count", json!({ "gte": 1 }));
        add("duration", json!({ "gte": lasts.as_secs() }));
        add("cpu_arch", json!({ "eq": "amd64" }));
        add("gpu_arch", json!({ "eq": "nvidia" }));
        add("inet_up_cost", json!({ "lte": TRAFFIC }));
        add("inet_down_cost", json!({ "lte": TRAFFIC }));
        if self.only_data_centers {
            add("datacenter", json!({ "eq": true }));
        }
        all
    }

    /// What is wrong with this offer. It is asked of every answer again, so that no change at Vast.ai lets a
    /// host below the floor in. What an offer does not say is below it.
    pub(crate) fn flaw(self, offer: &Value) -> Option<&'static str> {
        let number = |name: &str| offer[name].as_f64();
        let is = |name: &str, wanted: &str| offer[name].as_str() == Some(wanted);
        let cheap = |name: &str| number(name).is_some_and(|cost| (0.0..=TRAFFIC).contains(&cost));
        let rules = [
            (
                is("verification", "verified") && offer["is_vm_deverified"] != Value::Bool(true),
                "Vast.ai has not tested its host",
            ),
            (
                number("reliability").is_some_and(|part| part >= RELIABLE),
                "its host is away too often",
            ),
            (
                offer["direct_port_count"]
                    .as_u64()
                    .is_some_and(|ports| ports >= 1),
                "its host has no free port for ssh",
            ),
            (
                cheap("inet_up_cost") && cheap("inet_down_cost"),
                "its host asks too much for traffic",
            ),
            (
                offer["external"] != Value::Bool(true),
                "it is another market's",
            ),
            (
                is("cpu_arch", "amd64") && is("gpu_arch", "nvidia"),
                "the image does not run on its processors",
            ),
            (
                !self.only_data_centers || is_data_center(offer),
                "it is in no certified data center",
            ),
        ];
        rules.iter().find(|(holds, _)| !holds).map(|(_, why)| *why)
    }
}

fn is_data_center(offer: &Value) -> bool {
    offer["hosting_type"].as_u64() == Some(DATA_CENTER)
}

/// What a person sees of the host beside the price.
pub(crate) fn host(offer: &Value) -> String {
    let mut words = vec!["a stranger's machine".to_owned(), "verified".to_owned()];
    if is_data_center(offer) {
        words.push("in a certified data center".to_owned());
    }
    if let Some(part) = offer["reliability"].as_f64() {
        // Cut and not rounded, because 99.96 is not 100.
        words.push(format!("{:.1}% there", (part * 1000.0).floor() / 10.0));
    }
    if let Some(country) = offer["geolocation"].as_str().map(str::trim) {
        words.push(anyrig_types::words::clean(country));
    }
    if let Some(host) = offer["host_id"].as_u64() {
        words.push(format!("host {host}"));
    }
    words.join(", ")
}

/// The price of a GiB that leaves the host. Vast.ai says it for a GB, which is smaller.
pub(crate) fn traffic(offer: &Value) -> Option<Usd> {
    let price = money::charge(&offer["inet_up_cost"])?;
    let micros = u128::from(price.micros()) * (1 << 30);
    let micros = u64::try_from(micros.div_ceil(1_000_000_000)).ok()?;
    Some(Usd::from_micros(micros))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An offer that is just at the floor.
    pub(crate) fn offer() -> Value {
        json!({
            "id": 64_356_375, "ask_contract_id": 64_356_375, "verification": "verified",
            "reliability": 0.98, "direct_port_count": 1, "inet_up_cost": 0.06, "inet_down_cost": 0.0,
            "external": false, "cpu_arch": "amd64", "gpu_arch": "nvidia", "duration": 90_000.0,
            "hosting_type": 0, "geolocation": "Maryland, US", "host_id": 7, "num_gpus": 1,
            "gpu_name": "RTX 4090", "gpu_ram": 24_564, "cpu_ram": 7975, "cpu_cores_effective": 6.4,
            "min_bid": 0.2, "is_bid": false, "search": { "totalHour": 0.3501 },
        })
    }

    #[test]
    fn whatever_is_below_the_floor_or_not_said_is_refused() {
        let floor = Floor::default();
        assert_eq!(floor.flaw(&offer()), None);
        for (field, wrong) in [
            ("verification", json!("deverified")),
            ("is_vm_deverified", json!(true)),
            ("reliability", json!(0.9799)),
            ("direct_port_count", json!(0)),
            ("inet_up_cost", json!(0.0601)),
            ("inet_down_cost", json!(0.0601)),
            ("inet_down_cost", json!(-1)),
            ("external", json!(true)),
            ("cpu_arch", json!("arm64")),
            ("gpu_arch", json!("amd")),
        ] {
            let mut below = offer();
            below[field] = wrong;
            assert!(floor.flaw(&below).is_some(), "{field}");
            if !["external", "is_vm_deverified"].contains(&field) {
                below[field] = Value::Null;
                assert!(floor.flaw(&below).is_some(), "{field} is missing");
            }
        }
        let only = Floor {
            only_data_centers: true,
        };
        let mut center = offer();
        assert!(only.flaw(&center).is_some());
        center["hosting_type"] = json!(1);
        assert_eq!(only.flaw(&center), None);
    }
}
