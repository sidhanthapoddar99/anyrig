//! One rental. Only named fields are read: the answers also hold what Jupyter and other
//! programs log in with, and none of that belongs here.

use std::net::IpAddr;

use anyrig_provider_contract::{Address, Failure, FailureKind, Machine, Seen, Thing};
use anyrig_types::money::Usd;
use jiff::Timestamp;
use serde_json::Value;

use crate::{label::Label, money};

/// The user of a rental, whose container has no other one.
const USER: &str = "root";
/// A rental in one of these states does not work, and no start ever comes out of them by itself.
const NEVER: [&str; 4] = ["exited", "stopped", "unknown", "offline"];

/// The number of a rental, exactly as Vast.ai writes it, because it becomes a part of an address.
pub(crate) fn number(id: &str) -> Result<u64, Failure> {
    let number = id
        .parse()
        .ok()
        .filter(|number: &u64| number.to_string() == id);
    number.ok_or_else(|| {
        let why = format!("{id:?} is no number of a rental at Vast.ai");
        Failure::new(FailureKind::Unsupported, why)
    })
}

pub(crate) fn moment(value: &Value) -> Option<Timestamp> {
    let seconds = value.as_f64().filter(|seconds| *seconds > 0.0)?;
    Timestamp::from_millisecond((seconds * 1000.0) as i64).ok()
}

/// A rental as Vast.ai describes it. What it did not say is nothing here.
#[derive(Clone, Debug)]
pub(crate) struct Rental {
    pub(crate) id: u64,
    pub(crate) text: Option<String>,
    /// What the text says, when anyrig wrote it.
    pub(crate) label: Option<Label>,
    /// What it is right now. Nothing until its host has begun with it.
    pub(crate) state: Option<String>,
    /// What it should be.
    pub(crate) wanted: Option<String>,
    pub(crate) is_bid: Option<bool>,
    /// For an hour, with its disk.
    pub(crate) price: Option<Usd>,
    pub(crate) started_at: Option<Timestamp>,
    /// When its owner takes the machine back. Then it is only stopped.
    pub(crate) until: Option<Timestamp>,
    address: Option<(IpAddr, u16)>,
    server_type: Option<String>,
}

impl Rental {
    pub(crate) fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        let label = text("label");
        let gpu = value["gpu_name"].as_str();
        Some(Self {
            id: value["id"].as_u64()?,
            label: label.as_deref().and_then(Label::read),
            text: label,
            state: text("actual_status"),
            wanted: text("intended_status"),
            is_bid: value["is_bid"].as_bool(),
            price: money::price(&value["dph_total"]),
            started_at: moment(&value["start_date"]),
            until: moment(&value["end_date"]),
            address: address(value),
            server_type: value["num_gpus"]
                .as_u64()
                .zip(gpu)
                .map(|(count, gpu)| format!("{count}x {gpu}")),
        })
    }

    fn is(&self, state: &str) -> bool {
        self.state.as_deref() == Some(state)
    }

    pub(crate) fn runs(&self) -> bool {
        self.is("running")
    }

    /// Whether it bills for its cards now or is about to.
    pub(crate) fn is_busy(&self) -> bool {
        self.runs() || self.is_on_its_way()
    }

    fn is_on_its_way(&self) -> bool {
        self.state
            .as_deref()
            .is_none_or(|state| ["created", "loading", "rebooting"].contains(&state))
    }

    /// Whether it works or may still come to work. A stopped one does neither, although its disk bills on.
    pub(crate) fn is_there(&self) -> bool {
        !self.is("stopped") && !self.is("exited")
    }

    /// A rental that was outbid. It would go on by itself when its bid wins again.
    pub(crate) fn is_taken(&self) -> bool {
        self.is_bid == Some(true) && self.is("stopped")
    }

    /// Why an hour of it costs more than this, or may do so.
    pub(crate) fn dearer(&self, most: Usd) -> Option<String> {
        let id = self.id;
        match self.price {
            Some(price) if price <= most => None,
            Some(price) => Some(format!(
                "Rental {id} at Vast.ai costs {price} an hour, and {most} was agreed to"
            )),
            None => Some(format!("Vast.ai does not say what rental {id} costs")),
        }
    }

    pub(crate) fn state_text(&self) -> &str {
        self.state.as_deref().unwrap_or("not started yet")
    }

    /// `otherwise` stands for the moment of the start while Vast.ai does not say it.
    pub(crate) fn machine(&self, otherwise: Timestamp) -> Machine {
        Machine {
            id: self.id.to_string(),
            tag: self.label.as_ref().map(|label| label.tag.clone()),
            pending: self.label.as_ref().is_some_and(|label| label.pending),
            // Its disk goes with it, and anyrig rents no volume.
            parts: Vec::new(),
            started_at: self.started_at.unwrap_or(otherwise),
            price_per_hour: self.price,
        }
    }

    pub(crate) fn seen(&self) -> Seen {
        let label = self.label.as_ref();
        Seen {
            thing: Thing::Server,
            id: self.id.to_string(),
            tag: label.map(|label| label.tag.clone()),
            pending: label.is_some_and(|label| label.pending),
            // The label of anyrig's own says all that stands in it with the fields beside.
            name: self.text.clone().filter(|_| label.is_none()),
            project: label.and_then(|label| label.project.clone()),
            server_type: self.server_type.clone(),
            state: self.state_text().to_owned(),
            started_at: self.started_at,
            planned_end: label.map(|label| label.end),
            bytes: None,
            price_per_hour: self.price,
        }
    }

    /// Where ssh answers. Never Vast.ai's own proxy, which is one more party in between.
    pub(crate) fn address(&self) -> Result<Option<Address>, Failure> {
        if let Some(state) = self.state.as_deref().filter(|state| NEVER.contains(state)) {
            let why = format!(
                "Rental {} at Vast.ai is {state}, so it never came to run",
                self.id
            );
            return Err(Failure::new(FailureKind::NoCapacity, why)
                .with_fix("Take another offer: anyrig types vast-ai"));
        }
        let address = self.address.filter(|_| self.runs());
        Ok(address.map(|(host, port)| Address {
            host: host.to_string(),
            port,
            user: USER.to_owned(),
        }))
    }
}

/// The host's own address and the port there that leads to the container's 22. The port comes as a text or as a
/// number. The host has to be an IP address, because it goes into the file that ssh reads.
fn address(value: &Value) -> Option<(IpAddr, u16)> {
    let host = value["public_ipaddr"].as_str()?.trim().parse().ok()?;
    let port = &value["ports"]["22/tcp"][0]["HostPort"];
    let number = port.as_u64().and_then(|port| u16::try_from(port).ok());
    let port = number.or_else(|| port.as_str()?.parse().ok())?;
    (port > 0).then_some((host, port))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rental(change: &Value) -> Rental {
        let mut value = json!({
            "id": 7, "actual_status": "running", "intended_status": "running", "is_bid": false,
            "public_ipaddr": "192.0.2.7", "ports": { "22/tcp": [{ "HostPort": "40022" }] },
            "dph_total": 0.5, "start_date": 1_767_225_600.5, "end_date": 1_767_312_000,
        });
        for (name, new) in change.as_object().expect("an object") {
            value[name] = new.clone();
        }
        Rental::read(&value).expect("a rental")
    }

    #[test]
    fn ssh_is_reached_only_at_a_direct_address_of_one_that_runs() {
        let found = rental(&json!({})).address().expect("fine").expect("there");
        assert_eq!((found.host.as_str(), found.port), ("192.0.2.7", 40022));
        let number = json!({ "ports": { "22/tcp": [{ "HostPort": 40022 }] } });
        assert!(rental(&number).address().expect("fine").is_some());
        for wait in [
            json!({ "actual_status": null }),
            json!({ "actual_status": "loading" }),
            json!({ "ports": [40022, 40023] }),
            json!({ "ports": null }),
            json!({ "public_ipaddr": "host.example\nProxyCommand x" }),
            json!({ "public_ipaddr": null, "ssh_host": "ssh5.vast.ai", "ssh_port": 1 }),
        ] {
            assert_eq!(rental(&wait).address(), Ok(None), "{wait}");
        }
        for state in NEVER {
            let failure = rental(&json!({ "actual_status": state })).address();
            assert_eq!(failure.expect_err(state).kind, FailureKind::NoCapacity);
        }
    }

    #[test]
    fn a_number_is_only_a_plain_one() {
        assert_eq!(number("123"), Ok(123));
        for wrong in ["", "+1", "01", "1/", "1?a", "-1", "x"] {
            assert!(number(wrong).is_err(), "{wrong}");
        }
    }
}
