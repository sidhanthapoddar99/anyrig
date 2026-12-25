//! A fleet, two pools and two models, as this computer's records would show them.

use anyrig_actions::start::How;
use anyrig_fleets::{
    fleet::{self, FleetState, FleetView, MemberState, MemberView, Tally, WorkKind},
    model::{self, ModelState, ModelView, Runs, SampleView},
    pool::{self, PoolState, PoolView, WaitingView},
};

use super::{at, record, usd};

const HOUR: i64 = 60;

fn member(number: u8, state: MemberState, task: Option<u32>) -> MemberView {
    MemberView {
        number: number.into(),
        id: record(100 + number),
        name: format!("bench-{number}"),
        state,
        price_per_hour: usd("0.36"),
        proved_end: (state != MemberState::Lost).then(|| at(2 * HOUR)),
        task,
        holds_results: number == 3,
    }
}

pub(crate) fn fleets() -> fleet::Listed {
    let bench = FleetView {
        id: record(90),
        name: "bench".to_owned(),
        description: String::new(),
        project: None,
        state: FleetState::Running,
        why: Some(
            "One server was lost, and $0.10 is left of its limit. That is too little for another one."
                .to_owned(),
        ),
        account: "work".to_owned(),
        provider: "fake".to_owned(),
        region: "nowhere-1".to_owned(),
        server_type: "t3.small".to_owned(),
        paid: How::OnDemand,
        wanted: 3,
        running: 2,
        lost: 1,
        replaced: 0,
        replaces: 2,
        work: WorkKind::Tasks,
        tasks: Tally {
            all: 100,
            left: 41,
            done: 57,
            failed: 1,
            lost: 1,
            given_up: 0,
            not_here: 1,
        },
        cost_so_far: Some(usd("1.46")),
        still_reserved: usd("1.44"),
        max_usd: usd("3"),
        price_per_hour: usd("0.72"),
        end: at(2 * HOUR),
        created_at: at(-2 * HOUR),
        members: vec![
            member(1, MemberState::Running, Some(59)),
            member(2, MemberState::Lost, None),
            member(3, MemberState::Running, None),
        ],
        task_list: Vec::new(),
    };
    fleet::Listed {
        read_at: at(0),
        fleets: vec![bench],
        problems: Vec::new(),
    }
}

pub(crate) fn pools() -> pool::Listed {
    let ci = PoolView {
        id: Some(record(91)),
        name: "ci".to_owned(),
        state: PoolState::On,
        why: None,
        account: Some("work".to_owned()),
        region: Some("nowhere-1".to_owned()),
        server_type: Some("c7i.2xlarge".to_owned()),
        paid: How::Spot,
        wanted: 2,
        ready: 1,
        starting: 1,
        in_use: 3,
        idle: "30m".to_owned(),
        open: Some("09:00-19:00".to_owned()),
        end: Some(at(6 * 24 * HOUR)),
        failed: 0,
        day: Some(usd("10")),
        spent: Some(usd("4.10")),
        spent_waiting: Some(usd("1.25")),
        price_per_hour: usd("0.36"),
        waiting: vec![WaitingView {
            id: record(111),
            name: "ci-7".to_owned(),
            is_ready: true,
            proved_end: Some(at(HOUR)),
        }],
    };
    let night = PoolView {
        id: None,
        name: "night".to_owned(),
        state: PoolState::Off,
        region: None,
        server_type: None,
        paid: How::OnDemand,
        ready: 0,
        starting: 0,
        in_use: 0,
        open: None,
        end: None,
        spent: None,
        spent_waiting: None,
        price_per_hour: usd("0"),
        waiting: Vec::new(),
        ..ci.clone()
    };
    pool::Listed {
        read_at: at(0),
        pools: vec![ci, night],
        problems: Vec::new(),
    }
}

pub(crate) fn models() -> model::Listed {
    let chat = ModelView {
        id: record(92),
        name: "chat".to_owned(),
        state: ModelState::Answering,
        why: None,
        server: Some(record(112)),
        server_name: Some("chat".to_owned()),
        on_existing_server: false,
        provider: Some("fake".to_owned()),
        region: Some("nowhere-1".to_owned()),
        server_type: Some("g5.xlarge".to_owned()),
        runs: Runs::Image {
            name: "vllm/vllm-openai:v1.2.3".to_owned(),
            digest: None,
            words: vec!["--model".to_owned(), "Qwen/Qwen3-8B".to_owned()],
        },
        address: Some("http://127.0.0.1:41234/v1".to_owned()),
        is_reachable: true,
        key_file: None,
        secrets: Vec::new(),
        answered_at: Some(at(-HOUR)),
        restarts: 0,
        now: Some(SampleView {
            at: at(0),
            running: Some(2.0),
            waiting: Some(1.0),
            cache: Some(0.42),
            prompt_tokens: Some(1000.0),
            generation_tokens: Some(4000.0),
        }),
        tokens: Some(1_250_000),
        cost_so_far: Some(usd("1.21")),
        price_per_hour: Some(usd("1.21")),
        price_per_day: Some(usd("29.04")),
        price_per_million_tokens: Some(usd("0.97")),
        end: Some(at(20)),
        idle_seconds: Some(3600),
        idle_end: None,
        warnings: vec!["Its server ends in 20m".to_owned()],
        job: Some(record(113)),
        samples: Vec::new(),
    };
    let mine = ModelView {
        id: record(93),
        name: "mine".to_owned(),
        state: ModelState::Loading,
        why: Some("loading 3 of 7".to_owned()),
        server: Some(record(1)),
        on_existing_server: true,
        runs: Runs::Command {
            words: vec!["./serve.sh".to_owned()],
        },
        address: None,
        is_reachable: false,
        answered_at: None,
        now: None,
        tokens: None,
        cost_so_far: None,
        price_per_hour: None,
        price_per_day: None,
        price_per_million_tokens: None,
        end: None,
        idle_seconds: None,
        warnings: Vec::new(),
        ..chat.clone()
    };
    model::Listed {
        read_at: at(0),
        models: vec![chat, mine],
        problems: Vec::new(),
    }
}
