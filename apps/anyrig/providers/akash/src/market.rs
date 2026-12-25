//! Where the providers are, and whether one of them takes a server back.

use std::path::Path;

use anyrig_provider_contract::{Failure, Notice, Region};
use jiff::Timestamp;

use crate::{
    console::call::Caller,
    rental::sdl::ANYWHERE,
    seen::{
        deployment::{Deployment, Lease},
        ids::Id,
    },
};

impl Caller {
    pub(crate) async fn regions(&self, folder: &Path) -> Result<Vec<Region>, Failure> {
        let catalog = self.catalog(folder).await?;
        let region = |name: &str, count: u64| Region {
            name: name.to_owned(),
            // A region's name is all that a provider says of its place, and nobody checks it.
            place: None,
            country: None,
            at: None,
            is_on: Some(count > 0),
        };
        let all = catalog.regions.values().sum();
        let mut found = vec![region(ANYWHERE, all)];
        found.extend(
            catalog
                .regions
                .iter()
                .map(|(name, count)| region(name, *count)),
        );
        Ok(found)
    }

    pub(crate) async fn notice(&self, id: &Id) -> Result<Notice, Failure> {
        Ok(notice(&self.known(id).await?))
    }
}

/// A provider that wants its machine back marks the lease first. One that closes it leaves the deployment
/// open, because only the owner closes that.
fn notice(one: &Deployment) -> Notice {
    if let Some(lease) = one.live_lease() {
        return match &lease.reclamation {
            Some(_) => Notice::Leaving {
                at: deadline(lease),
            },
            None if lease.state == "reclaiming" => Notice::Leaving { at: None },
            None => Notice::None,
        };
    }
    if one.is_closed() || one.leases.is_empty() {
        Notice::None
    } else {
        Notice::Taken
    }
}

fn deadline(lease: &Lease) -> Option<Timestamp> {
    let seconds: i64 = lease
        .reclamation
        .as_ref()?
        .deadline
        .as_ref()?
        .parse()
        .ok()?;
    // A zero is how the network writes that there is none.
    Timestamp::from_second(seconds).ok().filter(|_| seconds > 0)
}
