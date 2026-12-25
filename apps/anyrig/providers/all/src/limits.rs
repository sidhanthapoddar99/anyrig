//! How many calls the providers allow that do not count their own requests.

use anyrig_base::budget::Bucket;

/// How a provider sorts its calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Read,
    Change,
    /// Ending something. Some providers count it apart.
    End,
}

/// The bucket that a call of this kind is taken from. `None` where nothing is planned. AWS counts each of its requests
/// itself, so to count them here too would take every call twice. Akash and Google Colab publish no number, and a
/// person's own servers have nobody who counts. A refusal still makes anyrig wait there, because the provider says
/// for how long.
pub(crate) fn bucket(provider: &str, kind: Kind) -> Option<Bucket> {
    Some(match (provider, kind) {
        // As the page on the limits of Azure's Resource Manager has them, for one subscription and login.
        ("azure", Kind::Read) => Bucket::each_second("reads", 250, 25),
        ("azure", Kind::Change) => Bucket::each_second("writes", 200, 10),
        ("azure", Kind::End) => Bucket::each_second("deletes", 200, 10),
        // Google names these two and gives no numbers. These are low ones to begin with, and a refusal empties the
        // bucket, so a wrong one costs a pause.
        ("google-cloud", Kind::Read) => Bucket {
            name: "reads",
            size: 600,
            per_minute: 600,
        },
        ("google-cloud", Kind::Change | Kind::End) => Bucket {
            name: "writes",
            size: 60,
            per_minute: 60,
        },
        // Vast.ai says that there is a shortest time between two calls of the same kind, and not how long it is. This
        // plans two at once and two each second. A refusal empties the bucket, so a wrong one costs a pause.
        ("vast-ai", Kind::Read) => Bucket::each_second("questions", 2, 2),
        ("vast-ai", Kind::Change | Kind::End) => Bucket::each_second("changes", 2, 2),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_call_is_counted_twice_and_an_end_has_room_of_its_own_where_the_provider_gives_it() {
        for kind in [Kind::Read, Kind::Change, Kind::End] {
            assert_eq!(bucket("aws", kind).map(|its| its.name), None);
            assert_eq!(bucket("ssh", kind).map(|its| its.name), None);
        }
        let name = |provider, kind| bucket(provider, kind).map(|its| its.name);
        assert_ne!(name("azure", Kind::End), name("azure", Kind::Change));
        for provider in ["azure", "google-cloud", "vast-ai"] {
            assert_ne!(name(provider, Kind::Read), name(provider, Kind::End));
        }
    }
}
