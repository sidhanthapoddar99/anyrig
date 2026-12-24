//! Snapshots for the tests. Nothing in them is real, and nothing in them depends on when a test runs.

use std::collections::BTreeMap;

use anyrig_config::{FIELDS, Setting};
use anyrig_inventory::view::{
    AccountView, Computer, CopyView, Day, Limit, OwnServerView, Problem, ProviderView, RunView,
    ServerView, SettingView, Settings, Share, Snapshot, Span, Spending,
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
    record::Direction,
    server::{Capacity, ServerState},
};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

const FILE: &str = "/home/sample/.anyrig/config.toml";

/// 14:05 on Christmas Day in UTC, which is the zone of every test.
pub(crate) fn now() -> Timestamp {
    "2026-12-25T14:05:30Z".parse().expect("a time")
}

fn at(minutes: i64) -> Timestamp {
    now() + SignedDuration::from_mins(minutes)
}

fn usd(text: &str) -> Usd {
    Usd::parse(text).expect("an amount")
}

fn record(number: u8) -> RecordId {
    RecordId::from_parts(1_790_000_000_000, [number; 10])
}

/// A new computer: no account, no server, no file.
pub(crate) fn empty() -> Snapshot {
    let cap = |span| Limit {
        account: None,
        span,
        cap: None,
        used: Usd::ZERO,
        reserved: Usd::ZERO,
        left: None,
        at_least: false,
    };
    let provider = |name: &str, title: &str, built| ProviderView {
        name: name.to_owned(),
        title: title.to_owned(),
        built,
    };
    Snapshot {
        read_at: now(),
        computer: Computer {
            id: NodeId::from_key_hash(&[7; 32]),
            name: "sample-desk".to_owned(),
            system: "linux".to_owned(),
            processor: "x86_64".to_owned(),
            version: "0.1.0".to_owned(),
            newer: None,
            home: "/home/sample/.anyrig".to_owned(),
        },
        servers: Vec::new(),
        runs: Vec::new(),
        copies: Vec::new(),
        spending: Spending {
            zone: "UTC".to_owned(),
            today: Usd::ZERO,
            month: Usd::ZERO,
            per_hour: Usd::ZERO,
            still_reserved: Usd::ZERO,
            days: days(|_| Usd::ZERO),
            by_account: Vec::new(),
            by_project: Vec::new(),
            at_least: false,
        },
        limits: vec![cap(Span::Day), cap(Span::Month)],
        providers: vec![
            provider("aws", "AWS", true),
            provider("google-cloud", "Google Cloud", false),
        ],
        accounts: Vec::new(),
        own_servers: Vec::new(),
        settings: settings(&[]),
        problems: Vec::new(),
    }
}

/// The last 30 days, today last.
fn days(cost: impl Fn(i64) -> Usd) -> Vec<Day> {
    let day = |ago: i64| Day {
        date: at(-ago * 24 * 60).to_string()[..10].to_owned(),
        cost: cost(ago),
    };
    (0..30).rev().map(day).collect()
}

/// The defaults, and these values from the file, each with its line.
pub(crate) fn settings(set: &[(&str, Value, usize)]) -> Settings {
    let default = |key: &str| match key {
        "tui.theme" => json!("auto"),
        "tui.clock" => json!("24-hour"),
        "tui.mouse" | "update.look" => json!(true),
        "defaults.hours" => json!(4),
        "caps.hours" => json!(24),
        _ => Value::Null,
    };
    let fields: Vec<_> = FIELDS
        .iter()
        .map(|field| {
            let its = set.iter().find(|(key, ..)| *key == field.key);
            SettingView {
                field: *field,
                value: its.map_or_else(|| default(field.key), |(_, value, _)| value.clone()),
                default: default(field.key),
                line: its.map(|(_, _, line)| *line),
            }
        })
        .collect();
    let in_force = fields.iter().map(|setting| Setting {
        key: setting.field.key.to_owned(),
        value: setting.value.clone(),
        line: setting.line,
        money: matches!(setting.field.key, "caps.day" | "caps.month"),
    });
    Settings {
        file: FILE.to_owned(),
        in_force: in_force.collect(),
        fields,
    }
}

/// Its number, name, project, state, and the minutes when it started, ends and was gone.
type Sample = (
    u8,
    &'static str,
    &'static str,
    ServerState,
    i64,
    i64,
    Option<i64>,
);

const SERVERS: [Sample; 9] = [
    (
        1,
        "old-crawler",
        "atlas",
        ServerState::Proved,
        -500,
        -31,
        None,
    ),
    (2, "data-pack", "", ServerState::Ending, -241, -1, None),
    (
        3,
        "atlas-train",
        "atlas",
        ServerState::Proved,
        -412,
        9,
        None,
    ),
    (4, "loom-bench", "loom", ServerState::Proved, -96, 144, None),
    (
        5,
        "tile-render",
        "atlas",
        ServerState::Pending,
        -1,
        239,
        None,
    ),
    (6, "ci-linux", "loom", ServerState::Wanted, 0, 240, None),
    (
        7,
        "fuzz-night",
        "loom",
        ServerState::Gone,
        -1700,
        -1460,
        Some(-1581),
    ),
    (
        8,
        "ci-linux",
        "loom",
        ServerState::Gone,
        -3100,
        -2860,
        Some(-2920),
    ),
    (
        9,
        "data-pack",
        "",
        ServerState::Gone,
        -44_000,
        -43_760,
        Some(-43_800),
    ),
];

fn server((number, name, project, state, started, end, gone): Sample) -> ServerView {
    let is_asked = state == ServerState::Wanted;
    let is_new = is_asked || state == ServerState::Pending;
    let (provider, server_type, region, price) = match number % 3 {
        0 => ("vast-ai", "1x RTX 4090", "se", "0.38"),
        1 => ("aws", "c7a.8xlarge", "us-east-1", "1.64224"),
        _ => ("google-cloud", "n2-standard-8", "europe-west4", "0.4278"),
    };
    let ran = SignedDuration::from_mins(gone.unwrap_or(0) - started);
    ServerView {
        id: record(number),
        name: name.to_owned(),
        description: String::new(),
        project: (!project.is_empty()).then(|| project.to_owned()),
        labels: BTreeMap::from([("purpose".to_owned(), "sample".to_owned())]),
        provider: provider.to_owned(),
        account: (number != 9).then(|| "main".to_owned()),
        profile: "sample-main".to_owned(),
        account_id: "111122223333".to_owned(),
        region: region.to_owned(),
        server_type: server_type.to_owned(),
        capacity: if number % 3 == 0 {
            Capacity::Spot
        } else {
            Capacity::OnDemand
        },
        state,
        open: state != ServerState::Gone,
        provider_id: (!is_asked).then(|| format!("i-0{number}2b3c4d")),
        price_per_hour: usd(price),
        created_at: at(started),
        started_at: (!is_asked).then(|| at(started)),
        proved_end: (!is_new).then(|| at(end)),
        reserved_end: at(end),
        gone_at: gone.map(at),
        cost_so_far: if is_asked {
            None
        } else {
            usd(price).per_hour_for(ran)
        },
        most_it_can_cost: usd(price).per_hour_for(SignedDuration::from_mins(end - started)),
        requester: NodeId::from_key_hash(&[7; 32]),
        mine: true,
    }
}

fn runs() -> Vec<RunView> {
    let run =
        |number: u8, server: u8, name: &str, words: &[&str], times: (i64, Option<i64>), code| {
            RunView {
                id: record(100 + number),
                server: record(server),
                server_name: Some(name.to_owned()),
                project: Some("loom".to_owned()),
                name: name.to_owned(),
                command: words.iter().map(|word| (*word).to_owned()).collect(),
                started_at: at(times.0),
                ended_at: times.1.map(at),
                exit_code: code,
            }
        };
    vec![
        run(
            1,
            4,
            "loom-bench",
            &["cargo", "bench", "--workspace"],
            (-92, None),
            None,
        ),
        run(
            2,
            2,
            "data-pack",
            &["./pack.sh", "2026-11"],
            (-237, Some(-3)),
            Some(0),
        ),
        run(
            3,
            7,
            "fuzz-night",
            &["cargo", "fuzz", "run", "parser"],
            (-1690, Some(-1585)),
            Some(1),
        ),
        run(
            4,
            8,
            "ci-linux",
            &["fastgate", "gate"],
            (-3090, Some(-2925)),
            None,
        ),
    ]
}

fn copies() -> Vec<CopyView> {
    let copy = |number: u8, server: u8, name: &str, direction, bytes, ended: Option<i64>| {
        let (here, there) = (format!("~/projects/{name}"), format!("~/{name}"));
        let (from, to) = match direction {
            Direction::Push => (here, there),
            Direction::Pull => (there, here),
        };
        CopyView {
            id: record(200 + number),
            server: record(server),
            server_name: Some(name.to_owned()),
            direction,
            from,
            to,
            bytes,
            started_at: at(-94),
            ended_at: ended.map(at),
        }
    };
    vec![
        copy(1, 4, "loom-bench", Direction::Push, None, None),
        copy(
            2,
            4,
            "loom-bench",
            Direction::Push,
            Some(48_213_991),
            Some(-93),
        ),
        copy(3, 7, "fuzz-night", Direction::Pull, Some(912), Some(-93)),
    ]
}

/// Something of everything, also of what goes wrong.
pub(crate) fn full() -> Snapshot {
    let mut snapshot = empty();
    snapshot.computer.newer = Some("0.2.0".to_owned());
    snapshot.servers = SERVERS.map(server).into();
    snapshot.runs = runs();
    snapshot.copies = copies();
    snapshot.spending = Spending {
        zone: "UTC".to_owned(),
        today: usd("8.204561"),
        month: usd("61.14"),
        per_hour: usd("4.95032"),
        still_reserved: usd("11.42"),
        days: days(|ago| match ago {
            0 => usd("8.204561"),
            1 => usd("4.31"),
            ago if ago % 4 == 0 => Usd::ZERO,
            ago => Usd::from_micros(ago.unsigned_abs() * 371_000),
        }),
        by_account: vec![Share {
            name: "main".to_owned(),
            servers: 8,
            seconds: 91_000,
            cost: usd("61.14"),
        }],
        by_project: ["loom", "atlas", ""]
            .into_iter()
            .zip(["40.02", "20.12", "1.00"])
            .map(|(name, cost)| Share {
                name: name.to_owned(),
                servers: 3,
                seconds: 30_000,
                cost: usd(cost),
            })
            .collect(),
        at_least: true,
    };
    let limit = |account: Option<&str>, span, cap: Option<&str>, at_least: bool| Limit {
        account: account.map(str::to_owned),
        span,
        cap: cap.map(usd),
        used: usd(if span == Span::Day { "10.48" } else { "61.14" }),
        reserved: usd("11.42"),
        left: cap.filter(|_| !at_least).map(|_| usd("7.129999")),
        at_least,
    };
    snapshot.limits = vec![
        limit(None, Span::Day, Some("40"), false),
        limit(None, Span::Month, Some("400"), true),
        limit(Some("main"), Span::Day, Some("12"), false),
        limit(Some("main"), Span::Month, None, false),
    ];
    snapshot.accounts = vec![AccountView {
        name: "main".to_owned(),
        provider: "aws".to_owned(),
        profile: "sample-main".to_owned(),
        region: Some("us-east-1".to_owned()),
        default: true,
        today: usd("8.204561"),
        month: usd("61.14"),
        open_servers: 6,
    }];
    snapshot.own_servers = vec![OwnServerView {
        name: "homelab".to_owned(),
        ssh: "homelab".to_owned(),
        description: "Workstation in the office, 32 cores and one GPU".to_owned(),
        price_per_hour: Some(usd("0.12")),
    }];
    snapshot.settings = settings(&[
        ("defaults.account", json!("main"), 3),
        ("caps.day", json!(40_000_000), 7),
        ("caps.month", json!(400_000_000), 8),
    ]);
    snapshot.problems = vec![Problem {
        refusal: Refusal::new(
            Cause::CannotTell,
            "old-crawler is past its end, and nothing says that it is gone. It may still bill",
            "Look for i-012b3c4d in the provider's own console, and end it there",
        ),
        server: Some(record(1)),
    }];
    snapshot
}

/// A config file that cannot be read. anyrig's defaults stand in the settings then.
pub(crate) fn wrong_file() -> Snapshot {
    let mut snapshot = full();
    snapshot.settings = settings(&[]);
    snapshot.accounts.clear();
    snapshot.own_servers.clear();
    snapshot.limits = empty().limits;
    let refusal = Refusal::new(
        Cause::Config,
        format!("{FILE}:3: unknown field `dya`, expected one of `day`, `month`, `hours`"),
        "Correct that line",
    );
    snapshot.problems.insert(0, refusal.into());
    snapshot
}

/// Every name is far too long, some of them in wide letters, and some would change the terminal.
pub(crate) fn long_names() -> Snapshot {
    const LONG: &str = "東京の機械\u{1b}[2J\n\t👩‍👩‍👧‍👦-a-name-that-nobody-would-ever-give-to-a-server-because-it-does-not-fit-anywhere";
    let long = |text: &mut String| *text = LONG.to_owned();
    let mut snapshot = full();
    for server in &mut snapshot.servers {
        for text in [
            &mut server.name,
            &mut server.description,
            &mut server.provider,
            &mut server.profile,
            &mut server.region,
            &mut server.server_type,
        ] {
            long(text);
        }
        server.project = Some(LONG.to_owned());
        server.price_per_hour = Usd::from_micros(u64::MAX);
        server.cost_so_far = Some(Usd::from_micros(u64::MAX));
    }
    for run in &mut snapshot.runs {
        run.command = vec![LONG.repeat(9)];
        run.server_name = Some(LONG.to_owned());
        run.exit_code = Some(i32::MIN);
    }
    for copy in &mut snapshot.copies {
        long(&mut copy.from);
        long(&mut copy.to);
        copy.bytes = Some(u64::MAX);
    }
    for account in &mut snapshot.accounts {
        long(&mut account.name);
        long(&mut account.profile);
    }
    for server in &mut snapshot.own_servers {
        long(&mut server.name);
        long(&mut server.description);
    }
    for share in &mut snapshot.spending.by_project {
        long(&mut share.name);
    }
    for day in &mut snapshot.spending.days {
        day.cost = Usd::from_micros(u64::MAX);
    }
    for limit in &mut snapshot.limits {
        limit.used = Usd::from_micros(u64::MAX);
        limit.cap = Some(Usd::from_micros(u64::MAX - 1));
    }
    long(&mut snapshot.computer.name);
    snapshot.spending.per_hour = Usd::from_micros(u64::MAX);
    for problem in &mut snapshot.problems {
        long(&mut problem.refusal.message);
    }
    snapshot
}
