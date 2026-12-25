//! A Console with one account and one deployment at most. It is stricter than the real one where money is at
//! stake: a start without an end is counted, although the real one would take it.

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::{Hands, KEY, wire::Asked};

pub(super) const OWNER: &str = "akash1owner00000";
pub(super) const DSEQ: &str = "30111007";
/// The block at the moment that the clock starts with, and how long one takes.
pub(super) const FIRST_BLOCK: i64 = 30_111_000;
pub(super) const BLOCK_MILLIS: i64 = 5_900;
pub(super) const BEHIND: SignedDuration = SignedDuration::from_mins(2);
/// The providers and what they ask for a block. The cheapest comes last.
pub(super) const BIDDERS: [(&str, &str); 3] = [
    ("akash1expensive0", "30.5"),
    ("akash1middle0000", "20.5"),
    ("akash1cheapest00", "10.5"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Break {
    CutBefore,
    CutAfter,
    Say(u16, &'static str),
}

pub(super) struct Lease {
    pub(super) provider: String,
    pub(super) price: String,
    at: Timestamp,
    /// The state in which the network ended it.
    pub(super) ended: Option<&'static str>,
}

pub(super) struct Deployment {
    pub(super) name: String,
    pub(super) hours: Option<i64>,
    made: Timestamp,
    pub(super) lease: Option<Lease>,
    pub(super) closed: Option<Timestamp>,
    pub(super) definition: Value,
}

pub(super) struct World {
    pub(super) hands: Hands,
    pub(super) start: Timestamp,
    pub(super) there: Option<Deployment>,
    pub(super) credits: &'static str,
    /// The region that stands in the deployment, whoever wrote it there.
    pub(super) region: Option<&'static str>,
    pub(super) has_bids: bool,
    /// The Console forgets the limit that a start asked for.
    pub(super) forgets_limit: bool,
    /// Whoever got the lease closes it in the same moment.
    pub(super) drops_leases: bool,
    pub(super) creates: u32,
    pub(super) lease_requests: u32,
    pub(super) keys_in_public: u32,
    /// The method and the start of the path, and what happens there. Each happens once, but one with `true`.
    pub(super) breaks: Vec<(&'static str, &'static str, Break, bool)>,
}

impl World {
    pub(super) fn new(hands: Hands) -> Self {
        Self {
            start: hands.read(),
            hands,
            there: None,
            credits: "20000000",
            region: None,
            has_bids: true,
            forgets_limit: false,
            drops_leases: false,
            creates: 0,
            lease_requests: 0,
            keys_in_public: 0,
            breaks: Vec::new(),
        }
    }

    pub(super) fn next_break(&mut self, asked: &Asked) -> Option<Break> {
        let fits = |(method, path, _, _): &(&str, &str, Break, bool)| {
            *method == asked.method && asked.path.starts_with(path)
        };
        let at = self.breaks.iter().position(fits)?;
        let (_, _, what, stays) = self.breaks[at];
        if !stays {
            self.breaks.remove(at);
        }
        Some(what)
    }

    pub(super) fn height(&self, moment: Timestamp) -> i64 {
        let millis = moment.as_millisecond() - self.start.as_millisecond();
        FIRST_BLOCK + millis / BLOCK_MILLIS
    }

    /// Until when the Console has read the network in. It says what is open right from the network, and the
    /// blocks and what is closed only from there.
    pub(super) fn read_in(&self) -> Timestamp {
        self.hands.read() - BEHIND
    }

    /// The Console closes at the limit.
    fn settle(&mut self) {
        let now = self.hands.read();
        let Some(there) = &mut self.there else { return };
        let (Some(hours), Some(lease)) = (there.hours, &mut there.lease) else {
            return;
        };
        let end = lease.at + SignedDuration::from_hours(hours);
        if there.closed.is_none() && now >= end {
            there.closed = Some(end);
            lease.ended.get_or_insert("closed");
        }
    }

    pub(super) fn answer(&mut self, asked: &Asked) -> (u16, Value) {
        self.settle();
        if let Some(public) = self.public(asked) {
            self.keys_in_public += u32::from(asked.key.is_some());
            return public;
        }
        if asked.key.as_deref() != Some(KEY) {
            return (
                401,
                json!({ "message": "Invalid API key", "code": "unauthorized" }),
            );
        }
        let there = format!("/v1/deployments/{DSEQ}");
        let settings = format!("/v2/deployment-settings/{DSEQ}");
        match (asked.method.as_str(), asked.path.as_str()) {
            ("GET", "/v1/organizations") => good(json!([{ "id": "org-1", "isActive": true }])),
            ("GET", "/v1/wallet-balances") => good(json!({
                "balances": [],
                "deploymentGrants": [{ "denom": "uact", "amount": self.credits }],
                "activeDeployments": [],
            })),
            ("POST", "/v1/deployments/validate") => good(json!({ "valid": true, "errors": [] })),
            ("POST", "/v1/deployments") => self.create(&asked.body["data"]),
            ("GET", "/v1/deployments") => self.list(asked),
            ("GET", "/v1/bids") => good(self.bids()),
            ("POST", "/v1/leases") => self.lease(&asked.body["leases"][0]),
            ("GET", "/v1/leases") => {
                let leases = self.shown().map(|shown| shown["leases"].clone());
                good(leases.unwrap_or_else(|| json!([])))
            }
            (method, path) if path == there => self.one(method, &asked.body["data"]),
            (method, path) if path == settings => self.settings(method, &asked.body["data"]),
            _ => (404, json!({ "message": "Not found", "code": "not_found" })),
        }
    }

    fn create(&mut self, data: &Value) -> (u16, Value) {
        self.creates += 1;
        let hours = data["runtimeLimitHours"]
            .as_i64()
            .filter(|_| !self.forgets_limit);
        self.there = Some(Deployment {
            name: data["name"].as_str().unwrap_or_default().to_owned(),
            hours,
            made: self.hands.read(),
            lease: None,
            closed: None,
            definition: data["definition"].clone(),
        });
        let made = json!({ "dseq": DSEQ, "manifest": "", "signTx": { "code": 0 } });
        (201, json!({ "data": made }))
    }

    fn bids(&self) -> Value {
        let late = SignedDuration::from_secs(30);
        let waits = |there: &&Deployment| self.hands.read() >= there.made + late;
        if !self.has_bids || self.there.as_ref().filter(waits).is_none() {
            return json!([]);
        }
        let bid = |(provider, amount): &(&str, &str)| {
            json!({
                "bid": { "id": id(provider), "state": "open", "price": { "denom": "uact", "amount": amount } },
                "escrow_account": { "state": { "state": "open" } },
            })
        };
        BIDDERS.iter().map(bid).collect()
    }

    fn lease(&mut self, asked: &Value) -> (u16, Value) {
        self.lease_requests += 1;
        let now = self.hands.read();
        let bid = BIDDERS.iter().find(|(name, _)| asked["provider"] == *name);
        let (Some(there), Some((provider, price))) = (&mut self.there, bid) else {
            return (
                400,
                json!({ "message": "no such bid", "code": "bad_request" }),
            );
        };
        // A lease that is there already is taken as it is, as the real one does.
        there.lease.get_or_insert_with(|| Lease {
            provider: (*provider).to_owned(),
            price: (*price).to_owned(),
            at: now,
            ended: self.drops_leases.then_some("closed"),
        });
        good(self.shown().expect("a deployment"))
    }

    fn list(&self, asked: &Asked) -> (u16, Value) {
        let wants_closed = asked.field("state") == Some("closed");
        let fits = |there: &&Deployment| {
            let search = asked.field("search").unwrap_or_default();
            let is_listed = match there.closed {
                None => !wants_closed,
                Some(closed) => wants_closed && closed <= self.read_in(),
            };
            is_listed && (there.name.contains(search) || DSEQ.contains(search))
        };
        let found = self.there.as_ref().filter(fits).and_then(|_| self.shown());
        let all: Vec<Value> = found.into_iter().collect();
        good(json!({ "deployments": all, "pagination": { "hasMore": false } }))
    }

    fn one(&mut self, method: &str, data: &Value) -> (u16, Value) {
        let now = self.hands.read();
        let Some(there) = &mut self.there else {
            return (
                404,
                json!({ "message": "Deployment not found", "code": "not_found" }),
            );
        };
        match method {
            "DELETE" => {
                there.closed.get_or_insert(now);
                if let Some(lease) = &mut there.lease {
                    lease.ended.get_or_insert("closed");
                }
                return good(json!({ "success": true }));
            }
            "PATCH" => there.name = data["name"].as_str().unwrap_or_default().to_owned(),
            _ => {}
        }
        good(self.shown().expect("a deployment"))
    }

    fn settings(&mut self, method: &str, data: &Value) -> (u16, Value) {
        let Some(there) = &mut self.there else {
            return (404, json!({ "message": "Not found", "code": "not_found" }));
        };
        if method == "PATCH" {
            let wanted = data["runtimeLimitHours"].as_i64();
            let is_good = matches!((there.hours, wanted), (Some(old), Some(new)) if new > old && new <= old + 48);
            if !is_good {
                return (
                    400,
                    json!({ "message": "Runtime limit can only be increased", "code": "bad_request" }),
                );
            }
            there.hours = wanted;
        }
        let ends = there.lease.as_ref().zip(there.hours);
        let ends =
            ends.map(|(lease, hours)| (lease.at + SignedDuration::from_hours(hours)).to_string());
        good(json!({
            "runtimeLimitHours": there.hours, "runtimeEndsAt": ends,
            "consoleCloseReason": null, "createdAt": there.made.to_string(),
        }))
    }

    /// The deployment as the Console shows it.
    fn shown(&self) -> Option<Value> {
        let there = self.there.as_ref()?;
        let until = there.closed.unwrap_or_else(|| self.hands.read());
        let state = if there.closed.is_some() {
            "closed"
        } else {
            "active"
        };
        let region = self.region.iter();
        let region: Vec<Value> = region
            .map(|region| json!({ "key": "location-region", "value": region }))
            .collect();
        let leases: Vec<Value> = there
            .lease
            .iter()
            .map(|lease| {
                json!({
                    "id": id(&lease.provider), "state": lease.ended.unwrap_or("active"),
                    "price": { "denom": "uact", "amount": lease.price }, "created_at": "1", "closed_on": "0",
                    "status": { "forwarded_ports": { "rig": [
                        { "port": 22, "externalPort": 31022, "host": "provider.example.com" },
                    ] } },
                })
            })
            .collect();
        Some(json!({
            "deployment": {
                "id": { "owner": OWNER, "dseq": DSEQ }, "state": state,
                "created_at": self.height(there.made).to_string(),
            },
            "leases": leases,
            "escrow_account": { "state": {
                "state": "open", "settled_at": self.height(until).to_string(),
                "transferred": [{ "denom": "uact", "amount": "1000" }], "funds": [],
            } },
            "name": there.name,
            "groups": [{ "group_spec": { "requirements": { "attributes": region } } }],
        }))
    }
}

fn id(provider: &str) -> Value {
    json!({ "owner": OWNER, "dseq": DSEQ, "gseq": 1, "oseq": 1, "provider": provider })
}

fn good(data: Value) -> (u16, Value) {
    (200, json!({ "data": data }))
}
