//! Every address of the Console that is asked, in one place, so that nothing else in this crate can name one.

use crate::seen::ids::Dseq;

pub(crate) const HOST: &str = "console-api.akash.network";

// These answer everybody, and get no key, because a key belongs only where it is needed.
pub(crate) const GPU_PRICES: &str = "/v1/gpu-prices";
pub(crate) const PLACEMENT: &str = "/v1/placement-options";
pub(crate) const PRICING: &str = "/v1/pricing";
pub(crate) const SCREENING: &str = "/v1/bid-screening";
pub(crate) const CHAIN: &str = "/v1/blockchain-status";
pub(crate) const FUNDING: &str = "/v1/deployment-funding-config";

pub(crate) const ORGANIZATIONS: &str = "/v1/organizations";
pub(crate) const BALANCES: &str = "/v1/wallet-balances";
pub(crate) const WALLET: &str = "/v1/wallet-settings";
pub(crate) const DEPLOYMENTS: &str = "/v1/deployments";
pub(crate) const VALIDATE: &str = "/v1/deployments/validate";
pub(crate) const LEASES: &str = "/v1/leases";

pub(crate) fn block(height: u64) -> String {
    format!("/v1/blocks/{height}")
}

pub(crate) fn deployment(dseq: &Dseq) -> String {
    format!("{DEPLOYMENTS}/{dseq}")
}

pub(crate) fn settings(dseq: &Dseq) -> String {
    format!("/v2/deployment-settings/{dseq}")
}

pub(crate) fn bids(dseq: &Dseq) -> String {
    format!("/v1/bids?dseq={dseq}")
}

pub(crate) fn leases_of(dseq: &Dseq) -> String {
    format!("{LEASES}?dseq={dseq}")
}

/// One page of the deployments. `search` holds only letters that need no encoding, because it is a record's ID.
pub(crate) fn page(state: &str, search: Option<&str>, skip: usize, limit: usize) -> String {
    let search = search.map(|text| format!("&search={text}"));
    format!(
        "{DEPLOYMENTS}?state={state}&skip={skip}&limit={limit}{}",
        search.unwrap_or_default()
    )
}
