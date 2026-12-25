//! A deployment as the Console describes it.

use anyrig_provider_contract::Failure;
use anyrig_types::money::Usd;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::{
    console::refused::unreadable,
    money::Coin,
    offer::price::{COIN, Coins},
    seen::{
        ids::{Dseq, Id, is_address},
        name::Name,
    },
};

pub(crate) const ACTIVE: &str = "active";
pub(crate) const CLOSED: &str = "closed";
/// A lease whose deployment has used up its money. The network never changes it again, so it never becomes
/// `closed`.
const OUT_OF_MONEY: &str = "insufficient_funds";

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Deployment {
    deployment: Core,
    pub(crate) leases: Vec<Lease>,
    pub(crate) escrow_account: Escrow,
    /// Nothing when the answer has no such field at all, which is something else than a deployment that has no
    /// name.
    #[serde(default, deserialize_with = "said")]
    name: Option<Option<String>>,
    /// Only in a list.
    #[serde(default)]
    pub(crate) groups: Vec<Value>,
}

fn said<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(from).map(Some)
}

#[derive(Clone, Debug, Deserialize)]
struct Core {
    id: Owned,
    state: String,
    /// The number of a block.
    created_at: String,
}

#[derive(Clone, Debug, Deserialize)]
struct Owned {
    owner: String,
    dseq: Dseq,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Escrow {
    pub(crate) state: EscrowState,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct EscrowState {
    /// The block until which `transferred` counts.
    pub(crate) settled_at: String,
    /// What went to the provider.
    #[serde(default)]
    pub(crate) transferred: Vec<Coin>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct LeaseId {
    pub(crate) dseq: Dseq,
    pub(crate) gseq: u64,
    pub(crate) oseq: u64,
    pub(crate) provider: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Lease {
    pub(crate) id: LeaseId,
    pub(crate) state: String,
    price: Coin,
    pub(crate) reason: Option<String>,
    pub(crate) reclamation: Option<Reclamation>,
    /// Nothing while the provider has not answered.
    #[serde(default)]
    pub(crate) status: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Reclamation {
    /// In seconds since 1970.
    pub(crate) deadline: Option<String>,
}

impl Lease {
    /// Everything but one that the network has ended for good can bill, also in a state that nobody knows here.
    pub(crate) fn is_live(&self) -> bool {
        ![CLOSED, OUT_OF_MONEY].contains(&self.state.as_str())
    }

    /// The most that an hour of it costs. Any other coin than the one that is counted is an error.
    pub(crate) fn per_hour(&self) -> Result<Usd, Failure> {
        let price = Some(&self.price)
            .filter(|price| price.denom == COIN)
            .and_then(|price| Coins::spent(&price.amount)?.per_hour());
        price.ok_or_else(|| {
            let Coin { denom, amount } = &self.price;
            unreadable("a lease", format!("its price is {amount:?} {denom:?}"))
        })
    }
}

impl Deployment {
    pub(crate) fn id(&self) -> Result<Id, Failure> {
        let Owned { owner, dseq } = &self.deployment.id;
        if !is_address(owner) {
            return Err(unreadable(
                "a deployment",
                format!("its owner is {owner:?}"),
            ));
        }
        Ok(Id {
            owner: owner.clone(),
            dseq: dseq.clone(),
        })
    }

    pub(crate) fn dseq(&self) -> &Dseq {
        &self.deployment.id.dseq
    }

    pub(crate) fn created_at(&self) -> &str {
        &self.deployment.created_at
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.deployment.state == CLOSED
    }

    /// Whether the network says that nothing of it can bill any more. A deployment that is still open holds its
    /// deposit, also when each of its leases has ended.
    pub(crate) fn is_over(&self) -> bool {
        self.is_closed() && self.live_lease().is_none()
    }

    pub(crate) fn live_lease(&self) -> Option<&Lease> {
        self.leases.iter().find(|lease| lease.is_live())
    }

    pub(crate) fn name(&self) -> Result<Option<&str>, Failure> {
        let name = self.name.as_ref();
        let name = name.ok_or_else(|| unreadable("a deployment", "it does not say its name"))?;
        Ok(name.as_deref())
    }

    /// What its name says. Nothing for one that anyrig did not name.
    pub(crate) fn mark(&self) -> Result<Option<Name>, Failure> {
        Ok(self.name()?.and_then(Name::read))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(state: &str, leases: &[&str], name: Option<Value>) -> Deployment {
        let lease = |state: &&str| {
            json!({
                "id": { "owner": "akash1abcdefgh", "dseq": "7", "gseq": 1, "oseq": 1, "provider": "akash1provider", "bseq": 0 },
                "state": state, "price": { "denom": "uact", "amount": "100.5" }, "created_at": "8", "closed_on": "0",
            })
        };
        let mut all = json!({
            "deployment": { "id": { "owner": "akash1abcdefgh", "dseq": "7" }, "state": state, "hash": "", "created_at": "7" },
            "leases": leases.iter().map(lease).collect::<Vec<_>>(),
            "escrow_account": { "state": { "state": "open", "settled_at": "8", "transferred": [], "funds": [] } },
        });
        if let Some(name) = name {
            all["name"] = name;
        }
        serde_json::from_value(all).expect("a deployment")
    }

    #[test]
    fn it_is_over_only_when_all_of_it_has_ended() {
        for leases in [
            &["closed"][..],
            &[],
            // How a deployment ends whose money was used up.
            &["insufficient_funds"],
            &["closed", "insufficient_funds"],
        ] {
            assert!(read("closed", leases, None).is_over(), "{leases:?}");
        }
        for (state, leases) in [
            ("active", &["closed"][..]),
            ("active", &[]),
            ("active", &["insufficient_funds"]),
            ("closed", &["active"]),
            ("closed", &["insufficient_funds", "active"]),
            ("closed", &["reclaiming"]),
            ("Closed", &["closed"]),
        ] {
            assert!(!read(state, leases, None).is_over(), "{state} {leases:?}");
        }
    }

    #[test]
    fn an_answer_without_a_name_is_not_one_without_a_mark() {
        read("active", &[], None).mark().expect_err("no field");
        assert_eq!(read("active", &[], Some(Value::Null)).mark(), Ok(None));
        assert_eq!(read("active", &[], Some(json!("web"))).mark(), Ok(None));
    }

    #[test]
    fn a_lease_in_another_coin_has_no_price() {
        let mut one = read("active", &["active"], None);
        assert_eq!(one.leases[0].per_hour(), Ok(Usd::from_micros(66_330)));
        one.leases[0].price.denom = "uakt".to_owned();
        one.leases[0].per_hour().expect_err("another coin");
    }
}
