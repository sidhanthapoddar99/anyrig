//! Buckets, snapshots, images and registries on behalf of a person: what stands around [`anyrig_storage`]. What was
//! left out is filled in here, and here stands what a person has to agree to first.

pub mod build;
pub mod copy;
pub mod dates;
pub mod find;
pub mod given;
pub mod make;
pub mod registry;
pub mod remove;

use anyrig_storage::{Outcome, Recovered};
use anyrig_types::kept::What;

use crate::{Settled, Settling};

/// What a cleaning up has done about one kept thing, when there is something to say.
pub(crate) fn settled(one: Recovered) -> Option<Settled> {
    let (outcome, problem) = match one.outcome {
        Outcome::Fine | Outcome::Busy => return None,
        Outcome::PastItsDate => (Settling::PastItsDate, None),
        Outcome::Gone => (Settling::Ended, None),
        Outcome::Refused(why) => (Settling::Ended, Some(why)),
        Outcome::Unsettled(why) => (Settling::Unsettled, Some(why)),
        Outcome::Noted(why) => (Settling::Noted, Some(why)),
    };
    Some(Settled {
        id: one.id,
        kept: Some(one.what.map_or("a kept thing", What::word)),
        outcome,
        problem,
    })
}
