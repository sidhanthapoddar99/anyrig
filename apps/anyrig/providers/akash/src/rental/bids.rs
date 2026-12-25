//! Waiting for bids, choosing one, and making the lease.

use anyrig_base::steps;
use anyrig_provider_contract::{Failure, FailureKind};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    console::{call::Caller, paths, refused::Refused},
    money::Coin,
    offer::price::{COIN, Coins},
    seen::{
        deployment::{Lease, LeaseId},
        ids::{Dseq, is_address},
    },
};

/// How long to wait for the first bid that fits. They usually come within a minute.
const WAIT: SignedDuration = SignedDuration::from_mins(3);
/// After it, because a cheaper one often comes a little later.
const MORE: i64 = 15;
const PAUSE: i64 = 3;
/// How many providers are tried, and how often one lease is asked for.
const PROVIDERS: usize = 3;
const TRIES: u32 = 3;
const OPEN: &str = "open";

#[derive(Clone, Debug, Deserialize)]
struct Listed {
    bid: Bid,
    escrow_account: Account,
}

#[derive(Clone, Debug, Deserialize)]
struct Bid {
    id: LeaseId,
    state: String,
    price: Coin,
}

#[derive(Clone, Debug, Deserialize)]
struct Account {
    state: AccountState,
}

#[derive(Clone, Debug, Deserialize)]
struct AccountState {
    state: String,
}

/// A bid that may win.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Choice {
    price: Coins,
    pub(crate) provider: String,
}

/// What came of asking for one lease.
enum Asked {
    Leased,
    /// This provider gave none. Another one may.
    Refused(Failure),
    /// The bid is not there any more.
    Late(Failure),
    /// Another try cannot help, or a lease may be there that does not work.
    Stop(Failure),
}

/// The bids that fit, the cheapest first, and with the same price by their address, so that the same bids
/// always bring the same choice.
///
/// The network keeps to the limit in the document too. It is checked again, because the money was set aside for
/// exactly that limit.
fn fitting(bids: &[Listed], dseq: &Dseq, limit: u64) -> Vec<Choice> {
    let fits = |one: &Listed| {
        let Bid { id, state, price } = &one.bid;
        let amount = Coins::spent(&price.amount).filter(|_| price.denom == COIN)?;
        let is_good = state == OPEN
            && one.escrow_account.state.state == OPEN
            && !amount.is_zero()
            && amount <= Coins::whole(limit)
            && id.dseq == *dseq
            && (id.gseq, id.oseq) == (1, 1)
            && is_address(&id.provider);
        is_good.then(|| Choice {
            price: amount,
            provider: id.provider.clone(),
        })
    };
    let mut all: Vec<Choice> = bids.iter().filter_map(fits).collect();
    all.sort();
    all
}

impl Caller {
    async fn bids(&self, dseq: &Dseq, limit: u64) -> Result<Vec<Choice>, Refused> {
        let bids: Vec<Listed> = self.ask(&paths::bids(dseq)).await?;
        Ok(fitting(&bids, dseq, limit))
    }

    async fn first_bids(&self, dseq: &Dseq, limit: u64) -> Result<Vec<Choice>, Refused> {
        let until = self.clock.now() + WAIT;
        loop {
            let found = self.bids(dseq, limit).await?;
            if !found.is_empty() {
                self.rest(MORE).await;
                return self.bids(dseq, limit).await;
            }
            if self.clock.now() >= until {
                return Ok(Vec::new());
            }
            self.rest(PAUSE).await;
        }
    }

    /// The leases of this deployment that can bill.
    async fn live_leases(&self, dseq: &Dseq) -> Result<Vec<Lease>, Refused> {
        let mut all: Vec<Lease> = self.ask(&paths::leases_of(dseq)).await?;
        all.retain(|lease| lease.id.dseq == *dseq && lease.is_live());
        Ok(all)
    }

    /// Makes one lease with the cheapest provider that takes it, and says which one that is. No lease is asked
    /// for after `latest`, because the end was worked out for a start that is over by then.
    pub(crate) async fn lease(
        &self,
        dseq: &Dseq,
        limit: u64,
        latest: Timestamp,
    ) -> Result<String, Failure> {
        let mut choices = self.first_bids(dseq, limit).await?;
        steps::reached("akash.bids");
        let mut last = Failure::new(
            FailureKind::NoCapacity,
            "No provider on Akash made a bid for this machine at this price",
        )
        .with_fix("Try another type, another region or a higher price");
        let mut has_read_again = false;
        let mut tried: Vec<String> = Vec::new();
        while let Some(choice) = choices
            .iter()
            .find(|one| !tried.contains(&one.provider))
            .cloned()
            .filter(|_| tried.len() < PROVIDERS)
        {
            // A second lease on one deployment would be a second server that nobody sees.
            if let Some(there) = self.live_leases(dseq).await?.first() {
                let why = format!(
                    "{last}. A lease with {} is there all the same",
                    there.id.provider
                );
                return Err(Failure::new(FailureKind::NoAnswer, why));
            }
            if self.clock.now() >= latest {
                return Err(Failure::new(
                    FailureKind::NoCapacity,
                    format!("Akash took too long to give a machine: {last}"),
                ));
            }
            match self.take(dseq, &choice.provider, latest).await {
                Asked::Leased => return Ok(choice.provider),
                Asked::Stop(why) => return Err(why),
                Asked::Refused(why) => {
                    last = why;
                    tried.push(choice.provider);
                }
                Asked::Late(why) => {
                    last = why;
                    tried.push(choice.provider);
                    if !has_read_again {
                        has_read_again = true;
                        choices = self.bids(dseq, limit).await?;
                    }
                }
            }
        }
        Err(last)
    }

    async fn take(&self, dseq: &Dseq, provider: &str, latest: Timestamp) -> Asked {
        let lease = json!({ "dseq": dseq, "gseq": 1, "oseq": 1, "provider": provider });
        let body = json!({ "leases": [lease] });
        let mut last = Failure::new(FailureKind::NoAnswer, "Akash gave no lease");
        for attempt in 0..TRIES {
            if attempt > 0 {
                self.rest(5).await;
                if self.clock.now() >= latest {
                    break;
                }
            }
            let asked = self
                .change::<Value>("POST", paths::LEASES, Some(&body))
                .await;
            steps::reached("akash.leased");
            let why = match asked {
                Ok(_) => return Asked::Leased,
                Err(why) => why,
            };
            let is_late = why.failure.message.contains("no longer open");
            let as_kind = |kind| Failure::new(kind, why.failure.message.clone());
            match why.code.as_str() {
                "provider_unreachable" => return Asked::Refused(as_kind(FailureKind::NoCapacity)),
                "lease_closed_before_manifest" => {
                    return Asked::Stop(as_kind(FailureKind::NoCapacity));
                }
                // The lease is there and bills, and no other try can make it work.
                "provider_manifest_invalid" => {
                    return Asked::Stop(as_kind(FailureKind::Unsupported));
                }
                _ if why.status == Some(400) && is_late => {
                    return Asked::Late(as_kind(FailureKind::NoCapacity));
                }
                // The lease may be there, and then the same request only sends the document again. That is
                // also so with `manifest_not_delivered`.
                _ if why.failure.may_have_happened() => last = why.failure,
                _ => return Asked::Stop(why.failure),
            }
        }
        Asked::Stop(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bid(provider: &str, amount: &str, denom: &str, state: &str, dseq: &str) -> Listed {
        serde_json::from_value(json!({
            "bid": {
                "id": { "owner": "akash1owner000", "dseq": dseq, "gseq": 1, "oseq": 1, "provider": provider, "bseq": 0 },
                "state": state, "price": { "denom": denom, "amount": amount }, "created_at": "9",
            },
            "escrow_account": { "state": { "state": "open" } },
        }))
        .expect("a bid")
    }

    #[test]
    fn the_cheapest_bid_that_fits_wins() {
        let dseq = Dseq::try_from("7".to_owned()).expect("a number");
        let bids = [
            bid("akash1ccccccccc", "900.5", "uact", "open", "7"),
            bid("akash1bbbbbbbbb", "900.4", "uact", "open", "7"),
            bid("akash1aaaaaaaaa", "900.5", "uact", "open", "7"),
            // Above the limit, in another coin, closed, for another deployment, for nothing, and no number.
            bid(
                "akash1ddddddddd",
                "939.000000000000000001",
                "uact",
                "open",
                "7",
            ),
            bid("akash1ddddddddd", "1", "uakt", "open", "7"),
            bid("akash1ddddddddd", "1", "uact", "closed", "7"),
            bid("akash1ddddddddd", "1", "uact", "open", "8"),
            bid("akash1ddddddddd", "0.000", "uact", "open", "7"),
            bid("akash1ddddddddd", "cheap", "uact", "open", "7"),
        ];
        let order: Vec<String> = fitting(&bids, &dseq, 939)
            .into_iter()
            .map(|one| one.provider)
            .collect();
        assert_eq!(
            order,
            ["akash1bbbbbbbbb", "akash1aaaaaaaaa", "akash1ccccccccc"]
        );
        let whole = [bid("akash1ddddddddd", "939.000", "uact", "open", "7")];
        assert_eq!(fitting(&whole, &dseq, 939).len(), 1);
    }
}
