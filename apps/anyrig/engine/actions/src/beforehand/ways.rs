//! How a person can go on when a quota is full.

use anyrig_lifecycle::Lifecycle;
use anyrig_types::{server::Server, specs::Specs};

use crate::quota::{self, Room, room_for};
/// Whether the one can stand in for the other: as many CPUs and as much memory at least, no fewer GPUs, and built
/// the same way. A type that says nothing about itself never does.
pub(super) fn is_alike(one: &Specs, other: &Specs) -> bool {
    let gpus = |specs: &Specs| specs.gpus.as_ref().map(|gpus| gpus.count);
    one.cpus.is_some()
        && other.cpus.is_some()
        && one.cpus >= other.cpus
        && one.memory_mib.is_some()
        && other.memory_mib.is_some()
        && one.memory_mib >= other.memory_mib
        && gpus(one).is_some()
        && gpus(one) >= gpus(other)
        && one.arch == other.arch
}

/// The person's other accounts and regions that had room when somebody last asked. Nobody is asked for this.
pub(super) fn elsewhere(
    life: &Lifecycle<'_>,
    server: &Server,
    profile: &str,
    specs: &Specs,
    count: u64,
) -> Vec<String> {
    let mut all = Vec::new();
    for (name, account) in &life.config.accounts {
        let Some(region) = &account.region else {
            continue;
        };
        // Another login may be in the same region and have quotas of its own.
        let is_here = account.profile == profile && *region == server.region;
        if is_here || account.provider != life.provider.name() {
            continue;
        }
        let told = quota::before(life.home, &account.provider, &account.profile, region);
        let wanted = (server.server_type.as_str(), specs, server.capacity);
        if let Some(told) = told
            && matches!(room_for(&told.quotas, wanted, count, &[]), Room::For(_))
        {
            all.push(format!("--account {name} --region {region}"));
        }
    }
    all
}

/// How a person can go on.
pub(super) struct Ways<'a> {
    /// Types like the one that was asked for, which have room.
    pub(super) types: Vec<String>,
    pub(super) accounts: Vec<String>,
    /// How to ask the provider for more.
    pub(super) more: Option<&'a str>,
}

impl Ways<'_> {
    pub(super) fn text(self) -> String {
        let mut ways = Vec::new();
        if !self.types.is_empty() {
            ways.push(format!(
                "Take a type that has room: {}",
                self.types.join(", ")
            ));
        }
        if !self.accounts.is_empty() {
            let accounts = self.accounts.join(", or ");
            ways.push(format!("Go where there was room a while ago: {accounts}"));
        }
        ways.push(match self.more {
            Some(page) => format!("Ask the provider for more: {page}"),
            None => "End another server, or ask the provider for a higher quota".to_owned(),
        });
        ways.join(". ")
    }
}
