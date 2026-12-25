//! Buckets, snapshots and images of a computer that has something of everything.

use anyrig_inventory::view::KeptView;
use anyrig_types::kept::{Built, GIB, KeptState, UseFor, What};

use super::{at, record, usd};

fn one(number: u8, what: What, name: &str) -> KeptView {
    KeptView {
        id: record(number),
        what,
        name: name.to_owned(),
        project: Some("loom".to_owned()),
        labels: std::collections::BTreeMap::new(),
        provider: "aws".to_owned(),
        account: Some("main".to_owned()),
        profile: "main".to_owned(),
        account_id: "123456789012".to_owned(),
        region: "us-east-1".to_owned(),
        state: KeptState::Ready,
        open: true,
        provider_id: Some(format!("sample-{number}")),
        of: None,
        use_for: None,
        created_at: at(-3 * 24 * 60),
        delete_on: at(27 * 24 * 60),
        is_past: false,
        is_soon: false,
        goes_at_its_date: true,
        bytes: Some(8 * GIB),
        counts_as: 8 * GIB,
        read_at: Some(at(-60)),
        size_is_most: false,
        per_gib_month: usd("0.05"),
        per_month: usd("0.40"),
        cost_so_far: usd("0.04"),
        arch: None,
        disk_gib: None,
        built: None,
        gone_at: None,
    }
}

pub(super) fn all() -> Vec<KeptView> {
    vec![
        KeptView {
            use_for: Some(UseFor::Files),
            goes_at_its_date: false,
            is_past: true,
            delete_on: at(-60),
            ..one(201, What::Bucket, "results")
        },
        KeptView {
            of: Some(record(1)),
            size_is_most: true,
            ..one(202, What::Snapshot, "loom-before-update")
        },
        KeptView {
            built: Some(Built {
                list_name: "tools".to_owned(),
                recipe: "0".repeat(64),
                is_tried: true,
                needs_try: true,
                setup_seconds: Some(240),
            }),
            arch: Some("x86_64".to_owned()),
            disk_gib: Some(8),
            ..one(203, What::Image, "tools")
        },
        KeptView {
            state: KeptState::Ending,
            bytes: None,
            read_at: None,
            ..one(204, What::Snapshot, "old")
        },
    ]
}
