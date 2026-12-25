//! What a program that stays open does on its own: it deletes what is past its date, and finishes what stopped halfway.
//! Without it a snapshot would go on costing money until somebody starts something.

use std::collections::BTreeSet;

use anyrig_base::kept_proof::{FoundKept, KeptProof};
use anyrig_types::cause::Refusal;

use crate::Engine;

/// Settles every kept thing of this computer. A provider is asked only when something of ours is still open there.
///
/// One provider that does not answer holds no other one up. What went wrong needs no word here: the thing stays open
/// in its record, so it goes on counting against the caps, and every face names it as a problem.
pub async fn settle(engine: &Engine) -> Result<(), Refusal> {
    let mut logins = BTreeSet::new();
    for record in engine.store.list(true)?.sound {
        if record.kept().is_some() && record.owner == engine.node {
            logins.insert((record.account.provider, record.account.profile));
        }
    }
    for id in engine.home.kept_proofs()? {
        if let FoundKept::Whole(proof) = KeptProof::read(&engine.home, &id)? {
            logins.insert((proof.provider, proof.profile));
        }
    }
    for (name, profile) in logins {
        if let Ok(provider) = engine.provider(&name, &profile) {
            let _ = engine.keeping(&*provider).recover().await;
        }
    }
    Ok(())
}
