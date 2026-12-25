//! The rights that a login needs, as policies of IAM. Each part has a file of its own, because a login that only
//! starts servers should not be able to delete a bucket or to read the bill.

/// What it takes to start, find and end servers, and no more.
pub const POLICY: &str = include_str!("../policy.json");

/// The name of each further part, what it is for, and its policy. A login needs the first one beside it.
pub const POLICIES: [(&str, &str, &str); 6] = [
    (
        "spot",
        "say why AWS took a Spot server back",
        include_str!("../policies/spot.json"),
    ),
    (
        "room",
        "show regions, quotas and what the account has already paid for",
        include_str!("../policies/room.json"),
    ),
    (
        "images",
        "keep images and snapshots of servers",
        include_str!("../policies/images.json"),
    ),
    (
        "buckets",
        "make private buckets and copy files through them",
        include_str!("../policies/buckets.json"),
    ),
    (
        "registry",
        "pull container images from the account's registry",
        include_str!("../policies/registry.json"),
    ),
    (
        "money",
        "read the bill and the credits",
        include_str!("../policies/money.json"),
    ),
];

/// The part whose policy has this right, when the first policy lacks it.
pub(crate) fn file_with(right: &str) -> Option<(&'static str, &'static str)> {
    let quoted = format!("\"{right}\"");
    if POLICY.contains(&quoted) {
        return None;
    }
    let mut parts = POLICIES.iter();
    let part = parts.find(|(_, _, policy)| policy.contains(&quoted))?;
    Some((part.0, part.1))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Nothing that buys, changes the account, shares what is kept, or covers more than it names.
    #[test]
    fn no_policy_gives_a_right_that_buys_shares_or_changes_the_account() {
        for (name, _, policy) in POLICIES {
            let policy: Value = serde_json::from_str(policy).expect("JSON");
            for statement in policy["Statement"].as_array().expect("statements") {
                let actions = match &statement["Action"] {
                    Value::String(one) => vec![one.as_str()],
                    many => {
                        let many = many.as_array().expect("actions").iter();
                        many.map(|one| one.as_str().expect("a name")).collect()
                    }
                };
                for action in actions {
                    let (service, call) = action.split_once(':').expect("a service");
                    assert!(!action.contains('*'), "{name}: {action}");
                    assert!(!["iam", "account"].contains(&service), "{name}: {action}");
                    for no in ["Purchase", "Accept", "Request", "Modify", "PutBucketPolicy"] {
                        assert!(!call.starts_with(no), "{name}: {action}");
                    }
                }
            }
        }
    }

    /// The whole source of this crate, but for these files.
    fn source(but: &[&str]) -> String {
        fn read(folder: &std::path::Path, but: &[&str], all: &mut String) {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    read(&path, but, all);
                } else if but.iter().all(|name| !path.ends_with(name)) {
                    all.push_str(&std::fs::read_to_string(&path).expect("a source"));
                }
            }
        }
        let mut all = String::new();
        read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            but,
            &mut all,
        );
        all
    }

    /// No call that buys, that bills without an end, that changes the account or that shares what is kept.
    #[test]
    fn no_call_that_buys_or_shares_stands_in_the_source() {
        // This file names one of them itself, to keep it out of the policies.
        let source = source(&["rights.rs"]);
        for (what, of) in [
            ("Purchase", "ReservedInstancesOffering"),
            ("Create", "CapacityReservation"),
            ("Create", "SavingsPlan"),
            ("Request", "SpotInstances"),
            ("Request", "SpotFleet"),
            ("Request", "ServiceQuotaIncrease"),
            ("Enable", "Region"),
            ("Update", "CostAllocationTagsStatus"),
            ("Redeem", "Credits"),
            ("Modify", "ImageAttribute"),
            ("Modify", "SnapshotAttribute"),
            ("Put", "BucketPolicy"),
            ("Put", "BucketAcl"),
        ] {
            assert!(!source.contains(&format!("{what}{of}")), "{what}{of}");
        }
    }

    /// Each right is asked for somewhere, but for those that come with another call or that somebody else uses: the
    /// tags of something new, the files behind a signed address, and what Docker pulls with the login.
    #[test]
    fn no_policy_gives_a_right_that_nothing_uses() {
        // Both name every right, whether something asks for it or not.
        let source = source(&["rights.rs", "limits.rs", "throttle.rs"]);
        let free = [
            // No call, but a condition for one.
            "ec2:CreateAction",
            "ec2:CreateTags",
            "s3:TagResource",
            "s3:GetObject",
            "ecr:BatchCheckLayerAvailability",
            "ecr:BatchGetImage",
            "ecr:GetDownloadUrlForLayer",
        ];
        for (name, _, policy) in POLICIES {
            for right in policy.split('"').filter(|text| is_right(text)) {
                let (_, call) = right.split_once(':').expect("a service");
                let ends = [
                    format!("\"{call}\""),
                    format!(":{call}\""),
                    format!(".{call}\""),
                ];
                let is_used = ends.iter().any(|end| source.contains(end));
                assert!(is_used || free.contains(&right), "{name}: {right}");
            }
        }
    }

    /// And each right that a request names stands in one of them.
    #[test]
    fn every_right_that_a_request_names_can_be_given() {
        for right in source(&[]).split('"').filter(|text| is_right(text)) {
            let is_there = POLICY.contains(right) || file_with(right).is_some();
            assert!(is_there, "{right}");
        }
    }

    /// Such as `s3:CreateBucket`, for a service whose requests name their right in full.
    fn is_right(text: &str) -> bool {
        let services = [
            "billing",
            "ce",
            "ec2",
            "ecr",
            "s3",
            "savingsplans",
            "servicequotas",
        ];
        let parts = text.split_once(':');
        parts.is_some_and(|(service, call)| {
            services.contains(&service)
                && call.starts_with(|c: char| c.is_ascii_uppercase())
                && call.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    }
}
