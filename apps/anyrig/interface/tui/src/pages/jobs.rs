//! What is at work, and what came of it.

use anyrig_actions::jobs::{Job, State, StepState};
use anyrig_types::words::clean;
use ratatui::text::Line;

use super::{Cx, Details};
use crate::{
    app::work::JOB,
    theme::Role,
    widgets::{Block, Boxed, Item, Row},
};

const fn sign(state: State) -> (&'static str, Role) {
    match state {
        State::Running => ("◐", Role::Warn),
        State::Stopping => ("◑", Role::Warn),
        State::Done => ("✓", Role::Good),
        State::Stopped => ("○", Role::Dim),
        State::Failed => ("▲", Role::Bad),
    }
}

const fn step_sign(state: StepState) -> (&'static str, Role) {
    match state {
        StepState::ToDo => ("○", Role::Dim),
        StepState::Now => ("◐", Role::Text),
        StepState::Done => ("✓", Role::Good),
        StepState::NotDone => ("✗", Role::Bad),
    }
}

/// How far it is, in one line for any page.
pub(crate) fn news(job: &Job) -> (String, Role) {
    let (sign, role) = sign(job.state);
    let title = clean(&job.title);
    let step = job.steps.iter().find(|step| step.state == StepState::Now);
    let says = match (&job.failure, step) {
        (Some(failure), _) if !failure.left.may_run.is_empty() => {
            format!("{sign} {title}, and it may still cost money. Press 2 to see more")
        }
        (Some(failure), _) => format!("{sign} {title}. {}", failure.left.says),
        (None, Some(step)) => format!("{sign} {title} · {}", clean(&step.says)),
        (None, None) => format!("{sign} {title}"),
    };
    let role = if job.state == State::Failed {
        role
    } else {
        Role::Dim
    };
    (says, role)
}

/// How many failed and were not taken away yet.
pub(super) fn failed(cx: &Cx<'_>) -> usize {
    let jobs = cx.desk.jobs.iter();
    jobs.filter(|job| job.state == State::Failed).count()
}

/// Everything that this screen started, extended or ended lately.
pub(super) fn list(cx: &Cx<'_>) -> Option<Block> {
    let rows = cx.desk.jobs.iter().map(|job| {
        let (sign, role) = sign(job.state);
        Item::Row(Row {
            id: Some(format!("{JOB}{}", job.key)),
            name: clean(&job.title),
            what: "",
            value: Line::styled(format!("{sign} {}", job.state.word()), cx.theme.style(role)),
        })
    });
    let rows: Vec<_> = rows.collect();
    (!rows.is_empty()).then(|| Block::Boxed(Boxed::new("Asked for here", rows)))
}

pub(super) fn details(row: &str, cx: &Cx<'_>) -> Option<Details> {
    let job = cx.desk.job(row)?;
    let (its_sign, role) = sign(job.state);
    let mut items = vec![
        Item::Words(format!("{its_sign} {}", job.state.word()), role),
        Item::Gap,
    ];
    // What a person stopped is nothing bad.
    let bad = if job.state == State::Stopped {
        Role::Text
    } else {
        Role::Bad
    };
    for step in &job.steps {
        let (sign, role) = match step.state {
            StepState::NotDone => ("✗", bad),
            state => step_sign(state),
        };
        items.push(Item::Words(format!("{sign} {}", clean(&step.says)), role));
    }
    for note in &job.notes {
        items.push(Item::Gap);
        items.push(Item::Words(format!("{}.", clean(note)), Role::Dim));
    }
    let mut blocks = vec![Block::Boxed(Boxed::new(clean(&job.title), items))];
    if let Some(failure) = &job.failure {
        let mut items = super::refused(&failure.refusal);
        if let (State::Stopped, Some(first)) = (job.state, items.first_mut()) {
            *first = Item::Words(failure.refusal.message.clone(), Role::Text);
        }
        let may_run = !failure.left.may_run.is_empty();
        items.push(Item::Gap);
        let role = if may_run { Role::Bad } else { Role::Text };
        items.push(Item::Words(failure.left.says.clone(), role));
        blocks.push(Block::Boxed(Boxed::new("What came of it", items)));
    }
    if let Some(says) = &job.says {
        let mut items = vec![Item::Words(says.clone(), Role::Text)];
        if !job.facts.is_empty() {
            items.push(Item::Gap);
        }
        let facts = job.facts.iter();
        items.extend(facts.map(|fact| Item::Fact(fact.name, clean(&fact.value), Role::Text)));
        blocks.push(Block::Boxed(Boxed::new("What came of it", items)));
    }
    Some(Details {
        title: clean(&job.title),
        blocks,
    })
}
