//! What the engine would say to a start, an extension and an end, and work that is half done.

use anyrig_actions::jobs::{
    EndQuote, EndRow, Fact, Failure, Job, Kind, Left, State, Step, StepState,
};
use anyrig_types::cause::{Cause, Refusal};

use super::{now, record, usd};
use crate::app::work::Quote;

fn facts(all: &[(&'static str, &str)]) -> Vec<Fact> {
    let fact = |(name, value): &(&'static str, &str)| Fact {
        name,
        value: (*value).to_owned(),
    };
    all.iter().map(fact).collect()
}

const LEFT: [(&str, &str); 2] = [
    (
        "Left after it",
        "$17.38 of $40.00, last 24 hours, all accounts",
    ),
    ("", "$326.72 of $400.00, this month, all accounts"),
];

pub(crate) fn start() -> Quote {
    let numbers = [
        ("Price", "$0.36/h"),
        ("Ends by itself", "Fri 25 Dec 2026, 16:05, in 2h 00m"),
        ("Most it can cost", "$0.72"),
    ];
    let numbers = [&numbers[..], &LEFT].concat();
    let about = [
        ("Server", "render-7"),
        ("Type", "t3.small, on demand"),
        ("Where", "us-east-1 at aws"),
        ("Account", "main"),
    ];
    Quote {
        facts: facts(&numbers),
        all: facts(&[&about[..], &numbers].concat()),
        most: usd("0.72"),
        project: None,
        form: None,
        end: None,
        asks: "Start this server?".to_owned(),
        why: None,
        note: None,
    }
}

pub(crate) fn longer() -> Quote {
    let numbers = [
        ("Ends by itself", "Fri 25 Dec 2026, 16:29, in 2h 24m"),
        ("New end", "Fri 25 Dec 2026, 17:29, in 3h 24m"),
        ("Price", "$1.64224/h"),
        ("It adds", "$1.65"),
        ("Most it can cost", "$8.22"),
    ];
    let all = facts(&[&numbers[..], &LEFT].concat());
    Quote {
        facts: all.clone(),
        all,
        most: usd("8.22"),
        project: None,
        form: None,
        end: Some(now()),
        asks: String::new(),
        why: None,
        note: None,
    }
}

pub(crate) fn end(names: &[(&str, u8)]) -> EndQuote {
    let word = match names {
        [(name, _)] => (*name).to_owned(),
        several => several.len().to_string(),
    };
    let row = |(name, number): &(&str, u8)| EndRow {
        id: record(*number),
        name: (*name).to_owned(),
        server_type: "c7a.8xlarge".to_owned(),
        provider: "aws".to_owned(),
        time_left: "2h 24m".to_owned(),
    };
    EndQuote {
        servers: names.iter().map(row).collect(),
        asks: match names {
            [_] => format!("Type its whole name: {word}"),
            _ => format!("Type how many servers this ends: {word}"),
        },
        word,
    }
}

/// A start that waits for ssh, or one that failed there and left something.
pub(crate) fn job(state: State) -> Job {
    let has_failed = state == State::Failed;
    let second = if has_failed {
        StepState::NotDone
    } else {
        StepState::Now
    };
    let steps = [
        ("Ask the provider for the server", StepState::Done),
        ("Wait until it answers", second),
        (
            "Let the server prove that it ends by itself",
            StepState::ToDo,
        ),
    ];
    let id = record(77);
    let says = format!(
        "Server {id} may still run and cost money. anyrig settles it before its next start. To end it now: \
         anyrig down {id}"
    );
    Job {
        key: "sample".to_owned(),
        kind: Kind::Start,
        state,
        title: if has_failed {
            "Starting render-7 failed".to_owned()
        } else {
            "Starting render-7".to_owned()
        },
        servers: vec![id.clone()],
        began_at: now(),
        finished_at: has_failed.then(now),
        steps: steps
            .map(|(says, state)| Step {
                says: says.to_owned(),
                state,
            })
            .into(),
        notes: Vec::new(),
        says: None,
        facts: Vec::new(),
        failure: has_failed.then(|| Failure {
            refusal: Refusal::new(
                Cause::Unreachable,
                "aws cannot be reached",
                "Check the network, then try again",
            ),
            field: None,
            left: Left {
                may_run: vec![id],
                says,
            },
        }),
    }
}
