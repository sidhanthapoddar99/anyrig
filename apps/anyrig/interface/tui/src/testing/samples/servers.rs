//! Nine servers in every state, and what ran on them.

use std::collections::BTreeMap;

use anyrig_inventory::view::{CopyView, GroupView, RunView, ServerView};
use anyrig_types::{
    id::NodeId,
    money::Usd,
    record::{CopyOutcome, Direction},
    server::{Capacity, EndedHow, Group, ServerState, Taking},
};
use jiff::SignedDuration;

use super::{at, record, usd};

/// Its number, name, project, state, and the minutes when it started, ends and was gone.
pub(super) type Sample = (
    u8,
    &'static str,
    &'static str,
    ServerState,
    i64,
    i64,
    Option<i64>,
);

pub(super) const SERVERS: [Sample; 9] = [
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

/// Those of them that were started together, first to last. One is gone, and a fourth never came up.
const GROUP: [u8; 3] = [4, 5, 7];

pub(super) fn groups() -> Vec<GroupView> {
    vec![GroupView {
        name: "nightly".to_owned(),
        servers: GROUP.map(record).into(),
        open_servers: 2,
        asked: Some(4),
        price_per_hour: usd("1.2204"),
        cost_so_far: Some(usd("4.17")),
        most_it_can_cost: Some(usd("6.2")),
        first_end: at(144),
    }]
}

pub(super) fn server((number, name, project, state, started, end, gone): Sample) -> ServerView {
    let is_asked = state == ServerState::Wanted;
    let is_new = is_asked || state == ServerState::Pending;
    let (provider, server_type, region, price) = match number % 3 {
        0 => ("vast-ai", "1x RTX 4090", "se", "0.38"),
        1 => ("aws", "c7a.8xlarge", "us-east-1", "1.64224"),
        _ => ("google-cloud", "n2-standard-8", "europe-west4", "0.4278"),
    };
    let ran = SignedDuration::from_mins(gone.unwrap_or(0) - started);
    let cost = usd(price).per_hour_for(ran).filter(|_| !is_asked);
    let most = usd(price).per_hour_for(SignedDuration::from_mins(end - started));
    let mut labels = BTreeMap::from([("purpose".to_owned(), "sample".to_owned())]);
    let place = GROUP.iter().position(|one| *one == number);
    let group = place.map(|at| Group {
        id: record(GROUP[0]),
        name: "nightly".to_owned(),
        number: u32::try_from(at).expect("a few") + 1,
        asked: 4,
    });
    labels.extend(
        group
            .iter()
            .map(|it| (Group::LABEL.to_owned(), it.name.clone())),
    );
    let is_spot = number % 3 == 0;
    ServerView {
        id: record(number),
        name: name.to_owned(),
        description: String::new(),
        project: (!project.is_empty()).then(|| project.to_owned()),
        labels,
        provider: provider.to_owned(),
        account: (number != 9).then(|| "main".to_owned()),
        profile: "sample-main".to_owned(),
        account_id: "111122223333".to_owned(),
        region: region.to_owned(),
        server_type: server_type.to_owned(),
        capacity: if is_spot {
            Capacity::Spot
        } else {
            Capacity::OnDemand
        },
        state,
        open: state != ServerState::Gone,
        provider_id: (!is_asked).then(|| format!("i-0{number}2b3c4d")),
        price_per_hour: usd(price),
        own_price: None,
        price: anyrig_types::words::price(usd(price)),
        created_at: at(started),
        started_at: (!is_asked).then(|| at(started)),
        proved_end: (!is_new).then(|| at(end)),
        reserved_end: at(end),
        gone_at: gone.map(at),
        is_end_unknown: false,
        has_ssh: true,
        not_running_since: None,
        // Vast.ai says nothing before it takes one back.
        taking: Taking {
            now_per_hour: is_spot.then(|| usd("0.12")),
            gives_notice: is_spot.then_some(false),
            stands_still: is_spot,
            ended_how: gone.map(|_| EndedHow::ByYou),
            ..Taking::default()
        },
        cost_so_far: cost,
        cost: cost.map(anyrig_types::words::cost),
        most_it_can_cost: most,
        still_reserved: most.filter(|_| gone.is_none()).map(|most| {
            let spent = cost.map_or(0, Usd::micros);
            Usd::from_micros(most.micros().saturating_sub(spent))
        }),
        group,
        is_of_a_job: false,
        started_for: None,
        requester: NodeId::from_key_hash(&[7; 32]),
        mine: true,
        chosen_because: None,
    }
}

pub(super) fn runs() -> Vec<RunView> {
    let run =
        |number: u8, server: u8, name: &str, words: &[&str], times: (i64, Option<i64>), code| {
            RunView {
                id: record(100 + number),
                server: record(server),
                server_name: Some(name.to_owned()),
                project: Some("loom".to_owned()),
                name: name.to_owned(),
                command: words.iter().map(|word| (*word).to_owned()).collect(),
                folder: Some(format!("~/{name}")),
                started_at: at(times.0),
                ended_at: times.1.map(at),
                exit_code: code,
                provider: "aws".to_owned(),
                requester: NodeId::from_key_hash(&[7; 32]),
                ends_at: None,
                ended_by: None,
                may_still_run: false,
                cost: None,
                stdout: Some(format!(
                    "/home/me/.anyrig/runs/{}/stdout",
                    record(100 + number)
                )),
                stderr: Some(format!(
                    "/home/me/.anyrig/runs/{}/stderr",
                    record(100 + number)
                )),
                // The one that goes on, and one that broke off.
                is_sampled: [1, 4].contains(&number),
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

pub(super) fn copies() -> Vec<CopyView> {
    let copy = |number: u8, server: u8, name: &str, direction, bytes: Option<u64>, outcome| {
        let (here, there) = (format!("~/projects/{name}"), format!("~/{name}"));
        let (from, to) = match direction {
            Direction::Push => (here, there),
            Direction::Pull => (there, here),
        };
        CopyView {
            id: record(200 + number),
            server: record(server),
            server_name: Some(name.to_owned()),
            project: Some("loom".to_owned()),
            direction,
            from,
            to,
            files: bytes.map(|_| 1284),
            bytes,
            outcome,
            started_at: at(-94),
            ended_at: outcome.map(|_| at(-93)),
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
            Some(CopyOutcome::Whole),
        ),
        copy(
            3,
            7,
            "fuzz-night",
            Direction::Pull,
            None,
            Some(CopyOutcome::BrokenOff),
        ),
        copy(
            4,
            8,
            "ci-linux",
            Direction::Push,
            None,
            Some(CopyOutcome::NotKnown),
        ),
    ]
}
