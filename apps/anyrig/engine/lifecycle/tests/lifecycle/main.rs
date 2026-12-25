//! The lifecycle on the fake provider, which loses answers and is killed at every step.

mod caps;
#[cfg(target_os = "linux")]
mod containers;
mod crashes;
mod ends;
mod failures;
mod fifty;
mod groups;
mod keys;
mod looks;
mod own_server;
mod plans;
mod project;
mod proofs;
mod races;
mod reach;
mod rig;
mod room;
mod shared;
mod spot;
mod steps;
mod stops;
mod storm;
mod units;

/// The cloud of these tests: the fake as it is, which ends each server itself.
mod cloud {
    use std::path::Path;

    use anyrig_fake::Fake;
    use anyrig_provider_contract::Provider;

    /// What answers for the cloud as long as the test runs.
    pub(crate) struct Open;

    pub(crate) fn open(_fake: &Fake, _home: &Path) -> Open {
        Open
    }

    pub(crate) fn provider(fake: &Fake, _home: &Path) -> Box<dyn Provider> {
        Box::new(fake.clone())
    }
}
