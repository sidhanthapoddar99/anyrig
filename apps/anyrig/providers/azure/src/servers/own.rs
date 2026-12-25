//! What anyrig makes in the group of a server, under which names, and which version of Azure answers for it.

pub(crate) const GROUPS_API: &str = "api-version=2021-04-01";
pub(crate) const COMPUTE_API: &str = "api-version=2025-04-01";
pub(crate) const DISKS_API: &str = "api-version=2025-01-02";
pub(crate) const NETWORK_API: &str = "api-version=2025-01-01";
pub(crate) const SCHEDULE_API: &str = "api-version=2018-09-15";
pub(crate) const DEPLOY_API: &str = "api-version=2025-04-01";

pub(crate) const NO_GROUP: &[&str] = &["ResourceGroupNotFound"];
/// A thing in a group is also gone when its whole group is.
pub(crate) const NO_THING: &[&str] = &[
    "ResourceNotFound",
    "ParentResourceNotFound",
    "NotFound",
    "ResourceGroupNotFound",
];

/// What a start makes in the group, in the order in which it can be deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    Server,
    Disk,
    Card,
    Address,
    Schedule,
    Net,
    Firewall,
}

impl Own {
    pub(crate) const ALL: [Self; 7] = [
        Self::Server,
        Self::Disk,
        Self::Card,
        Self::Address,
        Self::Schedule,
        Self::Net,
        Self::Firewall,
    ];

    /// Whether a server has ended only once this is gone, because it bills or holds something that does. The
    /// others cost nothing, and a stranger's thing may use them for as long as it likes.
    pub(crate) const fn must_go(self) -> bool {
        matches!(self, Self::Server | Self::Disk | Self::Card | Self::Address)
    }

    pub(crate) const fn kind(self) -> &'static str {
        match self {
            Self::Server => "Microsoft.Compute/virtualMachines",
            Self::Disk => "Microsoft.Compute/disks",
            Self::Card => "Microsoft.Network/networkInterfaces",
            Self::Address => "Microsoft.Network/publicIPAddresses",
            Self::Schedule => "Microsoft.DevTestLab/schedules",
            Self::Net => "Microsoft.Network/virtualNetworks",
            Self::Firewall => "Microsoft.Network/networkSecurityGroups",
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Disk => "disk",
            Self::Card => "card",
            Self::Address => "address",
            // Azure's own tool gives this name to the schedule of a machine called "server".
            Self::Schedule => "shutdown-computevm-server",
            Self::Net => "net",
            Self::Firewall => "firewall",
        }
    }

    pub(crate) const fn api(self) -> &'static str {
        match self {
            Self::Server => COMPUTE_API,
            Self::Disk => DISKS_API,
            Self::Schedule => SCHEDULE_API,
            Self::Card | Self::Address | Self::Net | Self::Firewall => NETWORK_API,
        }
    }
}
