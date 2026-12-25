//! What the providers would say to the pages that only look.

use anyrig_actions::{
    accounts::{Checked, State},
    everything::{Held, Holding, Kind, Whose},
    types::{Asked, Has, Listing, Offered},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    specs::{Arch, Gpus, Specs},
    words::price,
};

use super::{at, record, usd};

fn offered(name: &str, hour: &str, specs: Specs) -> Offered {
    let price_per_hour = usd(hour);
    Offered {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        region: "us-east-1".to_owned(),
        server_type: name.to_owned(),
        capacity: Capacity::OnDemand,
        price_per_hour,
        price: price(price_per_hour),
        has: Has {
            cpus: specs.cpus_text(),
            memory: specs.memory_text(),
            gpus: specs.gpus_text(),
            arch: specs.arch_text(),
            all: specs.text(),
        },
        specs,
    }
}

fn specs(cpus: u32, gib: u64, arch: Arch, gpus: Option<(u32, &str, u64)>) -> Specs {
    Specs {
        cpus: Some(cpus),
        memory_mib: Some(gib * 1024),
        arch: Some(arch),
        gpus: Some(gpus.map_or(Gpus::NONE, |(count, model, gib)| Gpus {
            count,
            model: Some(model.to_owned()),
            memory_mib: Some(gib * 1024),
        })),
    }
}

pub(crate) fn types() -> Listing {
    let offers = vec![
        offered("t3.small", "0.0208", specs(2, 2, Arch::X86, None)),
        offered("x9.new", "0.5", Specs::default()),
        offered(
            "g5.xlarge",
            "1.006",
            specs(4, 16, Arch::X86, Some((1, "A10G", 24))),
        ),
        offered("c7g.8xlarge", "1.16", specs(32, 64, Arch::Arm, None)),
        offered("c7a.8xlarge", "1.64224", specs(32, 64, Arch::X86, None)),
        offered(
            "p5.48xlarge",
            "55.04",
            specs(192, 2048, Arch::X86, Some((8, "H100", 80))),
        ),
    ];
    Listing {
        asked: vec![
            Asked {
                account: "main".to_owned(),
                provider: "aws".to_owned(),
                region: Some("us-east-1".to_owned()),
                types: 812,
                as_of: Some(at(-190)),
                age: Some("3h 10m".to_owned()),
                old: None,
                problem: None,
            },
            Asked {
                account: "lab".to_owned(),
                provider: "aws".to_owned(),
                region: Some("eu-west-1".to_owned()),
                types: 0,
                as_of: None,
                age: None,
                old: None,
                problem: Some(expired()),
            },
        ],
        types: offers,
    }
}

fn expired() -> Refusal {
    Refusal::new(
        Cause::LoginExpired,
        "The login of profile sample-lab has expired",
        "Log in again: aws sso login --profile sample-lab",
    )
}

pub(crate) fn accounts() -> Vec<Checked> {
    vec![Checked {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        title: "AWS".to_owned(),
        profile: "sample-main".to_owned(),
        region: Some("us-east-1".to_owned()),
        state: State::NotReady,
        says: State::NotReady.word().to_owned(),
        account_id: Some("000000000000".to_owned()),
        may_start: Some(false),
        asked_about: Some("t3.small".to_owned()),
        missing: vec![Refusal::new(
            Cause::NotAllowed,
            "The login may not do ec2:DescribeVolumes",
            "Give it the rights that this prints: anyrig status --policy aws",
        )],
    }]
}

pub(crate) fn everything() -> Vec<Holding> {
    let held = |id: &str, name: Option<&str>, whose: Whose, kind: Kind| Held {
        kind,
        id: id.to_owned(),
        name: name.map(str::to_owned),
        whose,
        whose_text: whose.word().to_owned(),
        server: (whose == Whose::Ours).then(|| record(4)),
        project: (whose == Whose::Ours).then(|| "loom".to_owned()),
        region: "us-east-1".to_owned(),
        server_type: (kind == Kind::Server).then(|| "c7a.8xlarge".to_owned()),
        state: if kind == Kind::Server {
            "running"
        } else {
            "available"
        }
        .to_owned(),
        started_at: Some(at(-96)),
        planned_end: (whose != Whose::SomebodyElse).then(|| at(144)),
    };
    vec![Holding {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        regions: vec!["us-east-1".to_owned()],
        unseen: Vec::new(),
        old: None,
        things: vec![
            held("i-0sample01", Some("loom-bench"), Whose::Ours, Kind::Server),
            held(
                "i-0sample02",
                Some("web-frontend"),
                Whose::SomebodyElse,
                Kind::Server,
            ),
            held(
                "i-0sample03",
                Some("render-2"),
                Whose::OtherAnyrig,
                Kind::Server,
            ),
            held(
                "i-0sample04",
                Some("loom-bench"),
                Whose::CopiedTag,
                Kind::Server,
            ),
            held("vol-0sample5", None, Whose::SomebodyElse, Kind::Disk),
        ],
        problem: None,
    }]
}
