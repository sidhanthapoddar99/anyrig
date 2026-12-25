//! How often AWS lets each question be asked. The numbers hold for one account and one region, for all programs of the
//! account together. They are fixed here and never asked for, because a higher limit only makes anyrig more polite
//! than it has to be.

/// The limit of one call: how many go at once, and how many more in each second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// The right that the call needs, such as `ec2:RunInstances`.
    pub call: &'static str,
    pub at_once: u32,
    pub each_second: u32,
    /// AWS names no number for this one, so this is a careful one.
    pub is_careful: bool,
}

const fn known(call: &'static str, at_once: u32, each_second: u32) -> Limit {
    Limit {
        call,
        at_once,
        each_second,
        is_careful: false,
    }
}

const fn careful(call: &'static str) -> Limit {
    Limit {
        call,
        at_once: 1,
        each_second: 1,
        is_careful: true,
    }
}

/// The smallest limit is taken where one depends on how a question is put. What stands in no line here, such as a copy
/// into a bucket, has a limit that no person reaches.
pub const LIMITS: [Limit; 31] = [
    known("ec2:RunInstances", 5, 2),
    known("ec2:TerminateInstances", 100, 5),
    known("ec2:CreateTags", 100, 10),
    known("ec2:DeleteVolume", 100, 5),
    known("ec2:CreateSnapshot", 100, 5),
    known("ec2:DeleteSnapshot", 100, 5),
    known("ec2:DeregisterImage", 100, 5),
    known("ec2:CreateImage", 50, 5),
    known("ec2:DescribeInstances", 50, 10),
    known("ec2:DescribeVolumes", 50, 10),
    known("ec2:DescribeSnapshots", 50, 10),
    known("ec2:DescribeSecurityGroups", 50, 10),
    known("ec2:DescribeSpotInstanceRequests", 50, 10),
    known("ec2:DescribeCapacityReservations", 100, 20),
    known("ec2:DescribeImages", 100, 20),
    known("ec2:DescribeInstanceAttribute", 100, 20),
    known("ec2:DescribeInstanceTypes", 100, 20),
    known("ec2:DescribeRegions", 100, 20),
    known("ec2:DescribeReservedInstances", 100, 20),
    known("ec2:DescribeSpotPriceHistory", 100, 20),
    known("ec2:DescribeVpcs", 100, 20),
    known("ecr:GetAuthorizationToken", 500, 500),
    careful("ecr:DescribeImages"),
    careful("ecr:DescribeRepositories"),
    careful("billing:GetCredits"),
    careful("ce:GetCostAndUsage"),
    careful("ce:ListCostAllocationTags"),
    careful("pricing:GetProducts"),
    careful("savingsplans:DescribeSavingsPlans"),
    careful("servicequotas:ListServiceQuotas"),
    careful("ssm:GetParameter"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{POLICIES, POLICY};

    /// The rights of a bucket and those that only Docker uses have no line.
    #[test]
    fn every_call_of_a_policy_has_its_limit() {
        let policies = POLICIES.iter().map(|(_, _, policy)| *policy);
        for policy in policies.chain([POLICY]) {
            for right in policy.split('"') {
                let services = [
                    "ec2:",
                    "billing:",
                    "ce:",
                    "pricing:",
                    "savingsplans:",
                    "ssm:",
                ];
                let is_call = services.iter().any(|service| right.starts_with(service));
                // Such as `ec2:CreateAction`, which is a condition and no call.
                if is_call && right != "ec2:CreateAction" {
                    assert!(LIMITS.iter().any(|limit| limit.call == right), "{right}");
                }
            }
        }
        assert!(
            LIMITS
                .iter()
                .all(|limit| limit.at_once > 0 && limit.each_second > 0)
        );
    }
}
