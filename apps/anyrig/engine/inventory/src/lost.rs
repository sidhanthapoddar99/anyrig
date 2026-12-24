//! Servers that this computer started and that the database knows nothing about, as after it was lost. What
//! is left of each is its proof. It may still cost money, and nobody can tell how much.

use anyrig_base::{
    home::Home,
    proof::{Found, Proof, unreadable},
};
use anyrig_store::Records;
use anyrig_types::{cause::Refusal, id::RecordId};

use crate::view::Problem;

#[derive(Debug, Default)]
pub(crate) struct Lost {
    pub(crate) ids: Vec<RecordId>,
    /// Those whose proof can be read.
    pub(crate) proofs: Vec<Proof>,
    pub(crate) problems: Vec<Problem>,
}

impl Lost {
    /// `proofs` has to be read before the records. A start writes its record first, so one that is just at
    /// work never looks lost.
    pub(crate) fn among(proofs: Vec<RecordId>, records: &Records, home: &Home) -> Self {
        let mut lost = Self::default();
        for id in proofs.into_iter().filter(|id| !records.know(id)) {
            let refusal: Refusal = match Proof::read(home, &id) {
                // It was ended by its ID a moment ago.
                Ok(Found::Missing) => continue,
                Ok(Found::Unreadable) => unreadable(home, &id),
                Ok(Found::Whole(proof)) => {
                    let refusal = proof.not_recorded();
                    lost.proofs.push(*proof);
                    refusal
                }
                Err(why) => why,
            };
            lost.problems.push(refusal.into());
            lost.ids.push(id);
        }
        lost
    }
}
