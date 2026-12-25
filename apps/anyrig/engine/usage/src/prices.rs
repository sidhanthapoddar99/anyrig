//! The prices that an advice compares. They come from whoever keeps a list. Only when a person asks for today's
//! prices is a provider asked, and that changes nothing and costs nothing.

use anyrig_actions::{Engine, types::LIMIT};
use anyrig_provider_contract::Offer;
use anyrig_types::{
    cause::{Cause, Refusal},
    used::RunUse,
};
use tokio::time::timeout;

/// What the provider of this run sells in the run's region today.
pub async fn ask(engine: &Engine, used: &RunUse) -> Result<Vec<Offer>, Refusal> {
    let provider = engine.provider(&used.account.provider, &used.account.profile)?;
    match timeout(LIMIT, provider.offers(&used.region)).await {
        Ok(offers) => Ok(offers?),
        Err(_) => Err(Refusal::new(
            Cause::Unreachable,
            format!(
                "{} did not say its prices within {} seconds",
                used.account.provider,
                LIMIT.as_secs()
            ),
            "Check the network, then ask again",
        )),
    }
}
