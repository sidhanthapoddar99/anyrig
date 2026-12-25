//! Whether the quotas have room for more servers of one type.

use anyrig_provider_contract::Quota;
use anyrig_types::{server::Capacity, specs::Specs};

/// Whether another server has room under the quotas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Room<'a> {
    /// So many more certainly fit.
    For(u64),
    /// This quota has no room for all of them, only for so many.
    Full {
        quota: &'a Quota,
        takes: u64,
        used: u64,
        fits: u64,
    },
    NotKnown,
}

/// What one server takes of a quota, in the quota's own measure. `None` where the measure or the type is not
/// understood, because a guess would refuse a start that has room.
fn takes(quota: &Quota, specs: &Specs) -> Option<u64> {
    let measure = quota.measure.to_lowercase();
    let is = |words: &[&str]| words.iter().any(|word| measure.contains(word));
    if is(&["gpu", "accelerator"]) {
        specs.gpus.as_ref().map(|gpus| u64::from(gpus.count))
    } else if is(&["cpu", "core"]) {
        specs.cpus.map(u64::from)
    } else if is(&["server", "instance", "machine"]) {
        Some(1)
    } else {
        None
    }
}

/// Whether the quota counts servers of this type that are paid for this way.
fn counts(quota: &Quota, server_type: &str, capacity: Capacity) -> bool {
    quota.capacity.is_none_or(|its| its == capacity)
        && quota.server_types.iter().any(|name| name == server_type)
}

/// Whether `count` more servers of this type have room. `running` are those that the provider did not count yet: a
/// type, how it is paid for, and what it has.
pub(crate) fn room_for<'a>(
    quotas: &'a [Quota],
    (server_type, specs, capacity): (&str, &Specs, Capacity),
    count: u64,
    running: &[(String, Specs, Capacity)],
) -> Room<'a> {
    let (mut least, mut is_known, mut full) = (u64::MAX, false, None);
    let mut has_unknown = false;
    for quota in quotas {
        if !counts(quota, server_type, capacity) {
            continue;
        }
        let one = takes(quota, specs);
        let (Some(one), Some(used)) = (one, quota.used) else {
            has_unknown = true;
            continue;
        };
        // One that the quota's measure does not touch, such as a type without a GPU, has room without end.
        if one == 0 {
            is_known = true;
            continue;
        }
        let new = running
            .iter()
            .filter(|(name, _, how)| counts(quota, name, *how));
        let new = new.filter_map(|(_, its, _)| takes(quota, its)).sum::<u64>();
        let used = used.saturating_add(new);
        let fits = quota.most.saturating_sub(used) / one;
        is_known = true;
        if fits < least {
            least = fits;
            full = Some((quota, one, used));
        }
    }
    match full {
        // One that is certainly too small is enough, whatever the others are.
        Some((quota, takes, used)) if least < count => Room::Full {
            quota,
            takes,
            used,
            fits: least,
        },
        _ if has_unknown || !is_known => Room::NotKnown,
        _ => Room::For(least),
    }
}
