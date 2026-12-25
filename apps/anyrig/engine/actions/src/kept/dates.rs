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
    for (name, profile) in logins(engine)? {
        if let Ok(provider) = engine.provider(&name, &profile) {
            let _ = engine.keeping(&*provider).recover(false).await;
        }
    }
    Ok(())
}

/// The providers and the profiles with which this computer keeps something, by the records and by the proofs.
pub(crate) fn logins(engine: &Engine) -> Result<BTreeSet<(String, String)>, Refusal> {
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
    Ok(logins)
}

impl Engine {
    /// The IDs of everything that this computer still keeps and that may cost money, also what nobody can read. It asks
    /// no provider.
    pub fn still_kept(&self) -> Result<Vec<String>, Refusal> {
        let records = self.store.list(true)?;
        let ours = records
            .sound
            .iter()
            .filter(|record| record.owner == self.node && record.kept().is_some());
        let mut open: Vec<_> = ours.map(|record| record.id.to_string()).collect();
        let damaged = records.damaged.into_iter();
        open.extend(damaged.filter(|one| one.is_kept()).map(|one| one.id));
        for id in self.home.kept_proofs()? {
            if !open.iter().any(|one| one == id.as_str()) && self.store.get(&id)?.is_none() {
                open.push(id.to_string());
            }
        }
        Ok(open)
    }
}
