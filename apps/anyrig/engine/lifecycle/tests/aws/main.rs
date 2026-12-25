//! The same tests over AWS, as a stand-in on this computer answers for it. AWS ends no server by itself, so each
//! one has a timer inside.

#[path = "../lifecycle/caps.rs"]
mod caps;
#[path = "../lifecycle/crashes.rs"]
mod crashes;
#[path = "../lifecycle/failures.rs"]
mod failures;
#[path = "../lifecycle/groups.rs"]
mod groups;
mod inside;
#[path = "../lifecycle/keys.rs"]
mod keys;
#[path = "../lifecycle/looks.rs"]
mod looks;
#[path = "../lifecycle/own_server.rs"]
mod own_server;
#[path = "../lifecycle/plans.rs"]
mod plans;
#[path = "../lifecycle/project.rs"]
mod project;
#[path = "../lifecycle/proofs.rs"]
mod proofs;
#[path = "../lifecycle/races.rs"]
mod races;
#[path = "../lifecycle/reach.rs"]
mod reach;
#[path = "../lifecycle/rig.rs"]
mod rig;
#[path = "../lifecycle/room.rs"]
mod room;
#[path = "../lifecycle/steps.rs"]
mod steps;
#[path = "../lifecycle/stops.rs"]
mod stops;
#[path = "../lifecycle/storm.rs"]
mod storm;

/// The cloud of these tests: the servers of the fake, as AWS describes them.
mod cloud {
    use std::path::Path;

    use anyrig_aws_stand_in::{StandIn, Through, aws};
    use anyrig_fake::Fake;
    use anyrig_provider_contract::Provider;

    pub(crate) type Open = StandIn;

    pub(crate) fn open(fake: &Fake, home: &Path) -> Open {
        StandIn::open(fake, home)
    }

    pub(crate) fn provider(fake: &Fake, home: &Path) -> Box<dyn Provider> {
        Box::new(Through {
            fake: fake.clone(),
            aws: aws(fake, home),
        })
    }
}
