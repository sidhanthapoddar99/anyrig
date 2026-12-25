//! What the providers would say to the pages that only look.

use anyrig_actions::{
    accounts::{Checked, State},
    calls::Called,
    everything::{Held, Holding, Kind, Whose},
    quota::{AskedLimits, Limit, Limits},
    regions::{AskedRegions, CheapGpu, NOT_ASKED, RegionView, Regions},
    reserved::{self, Reserved},
    types::{Asked, Has, Listing, Offered},
};
use anyrig_types::{
    cause::{Cause, Refusal},
    server::Capacity,
    specs::{Arch, Gpus, Specs},
    words::price,
};

use anyrig_inventory::samples::{Amount, Gap, Percent, RunSamples, SampleView, Summary};
use jiff::SignedDuration;

use super::{at, record, usd};

/// The samples of the run that broke off: two minutes with a gap in the middle, on a server with a GPU or without.
pub(crate) fn samples(has_gpu: bool) -> RunSamples {
    let from = at(-3090);
    let after = |second: u32| from + SignedDuration::from_secs(second.into());
    let sample = |second: u32| {
        // It climbs, and falls back to nothing at each full half minute.
        let share = f64::from(second % 30) * 3.0;
        let amount = u64::from(second % 30) * 400_000_000;
        SampleView {
            at: after(second),
            second,
            seen_seconds: 1,
            cpu_percent: share,
            memory_bytes: 2_000_000_000 + amount,
            disk_read_bytes_per_second: Some(0),
            disk_written_bytes_per_second: Some(amount / 100),
            received_bytes_per_second: Some(amount / 9),
            sent_bytes_per_second: Some(1200),
            gpu_percent: has_gpu.then_some(100.0 - share),
            gpu_memory_bytes: has_gpu.then_some(7_000_000_000),
        }
    };
    let share = |average, highest| Percent { average, highest };
    let amount = |average, highest| Amount { average, highest };
    RunSamples {
        run: record(104),
        server: record(8),
        server_name: Some("ci-linux".to_owned()),
        command: vec!["fastgate".to_owned(), "gate".to_owned()],
        started_at: from,
        ended_at: Some(at(-2925)),
        ended_by: None,
        may_still_run: false,
        from,
        step_seconds: 1,
        cores: Some(8),
        memory_total_bytes: 32_000_000_000,
        gpus: Some(has_gpu.into()),
        gpu_memory_total_bytes: has_gpu.then_some(24_000_000_000),
        summary: Some(Summary {
            cpu_percent: share(43.5, 87.0),
            memory_bytes: amount(7_800_000_000, 13_600_000_000),
            disk_read_bytes_per_second: Some(amount(0, 0)),
            disk_written_bytes_per_second: Some(amount(58_000_000, 116_000_000)),
            received_bytes_per_second: Some(amount(644_000_000, 1_288_888_888)),
            sent_bytes_per_second: Some(amount(1200, 1200)),
            gpu_percent: has_gpu.then(|| share(56.5, 100.0)),
            gpu_memory_bytes: has_gpu.then(|| amount(7_000_000_000, 7_000_000_000)),
        }),
        samples: (1..=50).chain(71..=120).map(sample).collect(),
        gaps: vec![Gap {
            from: after(50),
            to: after(70),
            after_second: 50,
            seconds: 20,
        }],
        not_known: Vec::new(),
    }
}

fn offered(name: &str, hour: &str, specs: Specs) -> Offered {
    let price_per_hour = usd(hour);
    Offered {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        region: "us-east-1".to_owned(),
        server_type: name.to_owned(),
        capacity: Capacity::OnDemand,
        price_per_hour: Some(price_per_hour),
        price: price(price_per_hour),
        has: Has {
            cpus: specs.cpus_text(),
            memory: specs.memory_text(),
            gpus: specs.gpus_text(),
            arch: specs.arch_text(),
            all: specs.text(),
        },
        specs,
        now_per_hour: None,
        traffic_out_per_gib: None,
        least: None,
        most_servers: None,
        until: None,
        host: None,
        after_end_per_hour: None,
        distance_km: None,
        old: None,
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
                is_fresh: true,
                old: None,
                problem: None,
                note: None,
            },
            Asked {
                account: "lab".to_owned(),
                provider: "aws".to_owned(),
                region: Some("eu-west-1".to_owned()),
                types: 0,
                as_of: None,
                age: None,
                is_fresh: false,
                old: None,
                problem: Some(expired()),
                note: None,
            },
        ],
        types: offers,
    }
}

pub(crate) fn regions() -> Regions {
    let region = |name: &str, place: &str, types: Option<usize>, is_on: bool| RegionView {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        name: name.to_owned(),
        place: Some(place.to_owned()),
        country: Some("US".to_owned()),
        is_on: Some(is_on),
        on: if is_on { "yes" } else { "no" }.to_owned(),
        is_home: name == "us-east-1",
        types,
        types_text: types.map_or_else(|| NOT_ASKED.to_owned(), |count| count.to_string()),
        cheapest_gpu: types.map(|_| CheapGpu {
            server_type: "g5.xlarge".to_owned(),
            gpus: "1x A10G, 24 GiB".to_owned(),
            price_per_hour: usd("1.006"),
            price: price(usd("1.006")),
        }),
        cheapest_gpu_text: match types {
            Some(_) => "1x A10G, 24 GiB, $1.006/h".to_owned(),
            None => NOT_ASKED.to_owned(),
        },
        age: types.map(|_| "3h 10m".to_owned()),
    };
    let asked = |account: &str, regions: usize, problem: Option<Refusal>| AskedRegions {
        account: account.to_owned(),
        provider: "aws".to_owned(),
        regions,
        as_of: problem.is_none().then(|| at(-190)),
        age: problem.is_none().then(|| "3h 10m".to_owned()),
        problem,
    };
    Regions {
        regions: vec![
            region("us-east-1", "N. Virginia", Some(812), true),
            region("us-west-2", "Oregon", None, true),
            region("us-gov-west-1", "GovCloud", None, false),
        ],
        asked: vec![asked("main", 3, None), asked("lab", 0, Some(expired()))],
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
        calls: vec![Called {
            provider: "aws".to_owned(),
            profile: "sample-main".to_owned(),
            region: "us-east-1".to_owned(),
            name: "searches".to_owned(),
            last_minute: 212,
            at_once: 50,
            each_minute: 600,
            holds_until: Some(at(1)),
            refused_at: None,
            says: "looking around waits for 12s more".to_owned(),
        }],
        sign_in: None,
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
        bytes: None,
        price_per_hour: None,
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

pub(crate) fn quotas() -> Limits {
    let limit = |name: &str, most: u64, used: Option<u64>| Limit {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        region: "us-east-1".to_owned(),
        name: name.to_owned(),
        capacity: Some(Capacity::OnDemand),
        measure: "vCPUs".to_owned(),
        most,
        used,
        used_says: used.map_or_else(|| "not known".to_owned(), |used| format!("{used} vCPUs")),
        allowed_says: format!("{most} vCPUs"),
        percent: used.map(|used| used * 100 / most),
        is_close: used.is_some_and(|used| used * 5 >= most * 4),
        more: Some("https://example.com/quotas".to_owned()),
    };
    let asked = |account: &str, problem: Option<Refusal>| AskedLimits {
        account: account.to_owned(),
        provider: "aws".to_owned(),
        region: Some("us-east-1".to_owned()),
        age: problem.is_none().then(|| "0m".to_owned()),
        old: None,
        problem,
    };
    Limits {
        quotas: vec![
            limit("Running standard servers", 128, Some(104)),
            limit("Running P servers", 192, Some(0)),
            limit("Running G servers", 64, None),
        ],
        asked: vec![asked("main", None), asked("lab", Some(expired()))],
    }
}

pub(crate) fn reserved() -> reserved::Listing {
    let one = |id: &str, kind: &str, server_type: Option<&str>, free: Option<u32>| Reserved {
        account: "main".to_owned(),
        provider: "aws".to_owned(),
        id: id.to_owned(),
        kind: kind.to_owned(),
        region: server_type.map(|_| "us-east-1".to_owned()),
        server_type: server_type.map(str::to_owned),
        count: free.map(|free| free + 1),
        free,
        price_per_hour: free.map(|_| usd("1.006")),
        price: free.map_or_else(|| "not known".to_owned(), |_| price(usd("1.006"))),
        ends: Some(at(9_000)),
        ends_says: "in 6 days".to_owned(),
        is_wasted: free.is_some(),
    };
    reserved::Listing {
        reserved: vec![
            one(
                "cr-0sample1",
                "capacity reservation",
                Some("g5.xlarge"),
                Some(1),
            ),
            one("sp-0sample2", "savings plan", None, None),
        ],
        asked: vec![reserved::Asked {
            account: "main".to_owned(),
            provider: "aws".to_owned(),
            region: Some("us-east-1".to_owned()),
            count: Some(2),
            age: Some("0m".to_owned()),
            old: Some("The provider could not be reached".to_owned()),
            problem: None,
        }],
    }
}
