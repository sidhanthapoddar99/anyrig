//! Snapshots for the tests. Nothing in them is real, and nothing in them depends on when a test runs.

pub(crate) mod alone;
pub(crate) mod going;
mod kept;
pub(crate) mod looks;
mod servers;
pub(crate) mod work;

use anyrig_config::{FIELDS, Project, Setting};
use anyrig_inventory::{
    standing::OwnState,
    view::{
        AccountView, Computer, Day, Limit, OwnServerView, Problem, ProviderView, ServiceView,
        SettingView, Settings, Share, Snapshot, Span, Spending, WorkView,
    },
};
use anyrig_types::{
    cause::{Cause, Refusal},
    id::{NodeId, RecordId},
    money::Usd,
};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use self::servers::{SERVERS, copies, groups, runs, server};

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
        project: None,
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
        tried: false,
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
        open_servers: 0,
        waiting: Vec::new(),
        groups: Vec::new(),
        runs: Vec::new(),
        copies: Vec::new(),
        kept: Vec::new(),
        spending: Spending {
            zone: "UTC".to_owned(),
            today: Usd::ZERO,
            month: Usd::ZERO,
            per_hour: Usd::ZERO,
            still_reserved: Usd::ZERO,
            kept_month: Usd::ZERO,
            kept_per_month: Usd::ZERO,
            kept_at_least: false,
            days: days(|_| Usd::ZERO),
            by_account: Vec::new(),
            by_project: Vec::new(),
            at_least: false,
            open_at_least: false,
        },
        limits: vec![cap(Span::Day), cap(Span::Month)],
        units: Vec::new(),
        providers: vec![
            provider("aws", "AWS", true),
            provider("google-cloud", "Google Cloud", false),
        ],
        accounts: Vec::new(),
        project: None,
        own_servers: Vec::new(),
        settings: settings(&[]),
        service: ServiceView {
            says: "It has not run here yet. It starts by itself with the first server".to_owned(),
            log: "/home/sample/.anyrig/service/log".to_owned(),
            ..ServiceView::default()
        },
        problems: Vec::new(),
        notices: Vec::new(),
    }
}

/// The background service while it watches.
fn watching() -> ServiceView {
    let work = |title: &str, last: Option<i64>, next: i64, says: &str| WorkView {
        title: title.to_owned(),
        last: last.map(at),
        next: Some(at(next)),
        says: says.to_owned(),
        is_well: true,
    };
    ServiceView {
        runs: true,
        says: "It runs".to_owned(),
        process: Some(4711),
        version: Some("0.1.0".to_owned()),
        started_at: Some(at(-96)),
        work: vec![
            work(
                "Watch the open servers",
                Some(-3),
                2,
                "All stand as recorded",
            ),
            work(
                "Finish what stopped halfway",
                None,
                2,
                "Nothing was left halfway",
            ),
            work("Keep the prices fresh", Some(-35), 25, "1 list up to date"),
        ],
        ..empty().service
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
        "tui.mouse" | "update.look" | "usage.watch" => json!(true),
        "usage.idle_minutes" => json!(60),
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

/// Something of everything, also of what goes wrong.
pub(crate) fn full() -> Snapshot {
    let mut snapshot = empty();
    snapshot.service = watching();
    snapshot.computer.newer = Some("0.2.0".to_owned());
    snapshot.servers = SERVERS.map(server).into();
    snapshot.open_servers = snapshot.servers.iter().filter(|it| it.open).count();
    snapshot.runs = runs();
    snapshot.copies = copies();
    snapshot.groups = groups();
    snapshot.kept = kept::all();
    snapshot.spending = Spending {
        zone: "UTC".to_owned(),
        today: usd("8.204561"),
        month: usd("61.14"),
        per_hour: usd("4.95032"),
        still_reserved: usd("11.42"),
        kept_month: usd("0.16"),
        kept_per_month: usd("1.60"),
        kept_at_least: false,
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
        open_at_least: false,
    };
    let limit = |account: Option<&str>, span, cap: Option<&str>, at_least: bool| {
        let used = usd(if span == Span::Day { "10.48" } else { "61.14" });
        let (cap, reserved) = (cap.map(usd), usd("11.42"));
        let left = |cap: Usd| {
            let taken = used.micros() + reserved.micros();
            Usd::from_micros(cap.micros().saturating_sub(taken))
        };
        Limit {
            account: account.map(str::to_owned),
            project: None,
            span,
            cap,
            used,
            reserved,
            left: cap.filter(|_| !at_least).map(left),
            at_least,
        }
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
        id: None,
        name: "homelab".to_owned(),
        state: OwnState::NotConfirmed,
        next: OwnState::NotConfirmed.next("homelab"),
        ssh: Some("sid@homelab".to_owned()),
        description: "Workstation in the office, 32 cores and one GPU".to_owned(),
        price_per_hour: Some(usd("0.12")),
        host_key_fingerprint: None,
        asked_at: None,
        checked_at: None,
        system: None,
        specs: None,
        has: None,
        free_memory_mib: None,
        free_disk_mib: None,
        load_percent: None,
        tools_missing: None,
        clock_off_seconds: None,
        folder: Some("~/anyrig-work".to_owned()),
        via: None,
        tunnel: None,
        open_runs: 0,
        seconds_used: Some(0),
        cost: Some(Usd::ZERO),
    }];
    snapshot.settings = settings(&[
        ("defaults.account", json!("main"), 3),
        ("caps.day", json!(40_000_000), 7),
        ("caps.month", json!(400_000_000), 8),
    ]);
    snapshot.problems = vec![Problem {
        refusal: Refusal::new(
            Cause::CannotTell,
            "old-crawler should have ended 8h 20m ago, and anyrig cannot confirm that it has stopped. It may still \
             cost money",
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
    snapshot.service = ServiceView {
        note: Some(
            "The background service does not run, so nobody watches while no terminal is open. Each server still \
             ends by itself. Start it: anyrig service start"
                .to_owned(),
        ),
        ..empty().service
    };
    let refusal = Refusal::new(
        Cause::Config,
        format!("{FILE}:3: unknown field `dya`, expected one of `day`, `month`, `hours`"),
        "Correct that line",
    );
    snapshot.problems.insert(0, refusal.into());
    snapshot
}

/// In a folder with a project file that narrows everything there is.
pub(crate) fn in_a_project() -> Snapshot {
    let mut snapshot = full();
    snapshot.project = Some(Project {
        file: "/home/sample/code/loom/anyrig.toml".to_owned(),
        name: "loom".to_owned(),
        providers: vec!["aws".to_owned()],
        region: Some("us-east-1".to_owned()),
        day: Some(usd("5")),
        hours: Some(4),
        image: None,
        labels: [("team".to_owned(), "red".to_owned())].into(),
    });
    let day = snapshot.limits[0].clone();
    snapshot.limits.push(Limit {
        project: Some("loom".to_owned()),
        cap: Some(usd("5")),
        used: usd("2.63"),
        reserved: usd("0.40"),
        left: Some(usd("1.97")),
        ..day
    });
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
    for group in &mut snapshot.groups {
        long(&mut group.name);
        group.price_per_hour = Usd::from_micros(u64::MAX);
        group.most_it_can_cost = Some(Usd::from_micros(u64::MAX));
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
    snapshot.project = in_a_project().project;
    if let Some(project) = &mut snapshot.project {
        long(&mut project.name);
        long(&mut project.file);
        project.region = Some(LONG.to_owned());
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
