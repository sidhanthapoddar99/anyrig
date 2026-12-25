//! The use of a server in words, so that every face says it alike.

use anyrig_inventory::view::ServerView;
use anyrig_types::{
    look::{Filled, Look},
    specs::NOT_KNOWN,
    words::{bytes, span},
};
use jiff::Timestamp;

use crate::{
    between::Stretch,
    idle::Use,
    view::{Is, Stands, Words},
};

pub(super) fn stands(its: &Use, server: &ServerView, now: Timestamp) -> Stands {
    match its {
        Use::Busy => Stands {
            is: Is::Busy,
            word: "● busy".to_owned(),
            idle_since: None,
            why: None,
            fix: None,
        },
        Use::Idle { since } => Stands {
            is: Is::Idle,
            word: format!("○ idle for {}", span(now.duration_since(*since))),
            idle_since: Some(*since),
            why: None,
            fix: Some(end(server)),
        },
        Use::NotKnown { why } => Stands {
            is: Is::NotKnown,
            word: format!("? {NOT_KNOWN}"),
            idle_since: None,
            why: Some(why.clone()),
            fix: None,
        },
    }
}

/// The command that ends it. A person types it, and it asks first. A name that a shell would read as something
/// else is not written there, and the ID never is one.
pub(crate) fn end(server: &ServerView) -> String {
    let is_plain = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    if is_plain(&server.name) {
        format!("anyrig down {}", server.name)
    } else {
        format!("anyrig down {}", server.id)
    }
}

pub(super) fn words(last: Option<&Look>, stretch: Option<&Stretch>, now: Timestamp) -> Words {
    let known = |text: Option<String>| text.unwrap_or_else(|| NOT_KNOWN.to_owned());
    let filled = |its: Option<Filled>| known(its.map(of));
    let gpu = last.and_then(|look| look.gpus).map(|gpus| {
        if gpus.count == 0 {
            return "none".to_owned();
        }
        let many = match gpus.count {
            1 => String::new(),
            many => format!(" of {many}"),
        };
        format!("{}%{many}, {}", whole(gpus.busy), of(gpus.memory))
    });
    let cpu = stretch.and_then(|its| its.cpu).map(|cpu| {
        let cores = last
            .and_then(|look| look.cores)
            .map_or_else(String::new, |cores| {
                format!(" of {}", anyrig_types::words::count(cores as usize, "core"))
            });
        format!("{}%{cores}", whole(cpu))
    });
    let network = stretch.and_then(|its| its.received.zip(its.sent));
    let looked = last.map(|look| format!("{} ago", span(now.duration_since(look.at))));
    Words {
        cpu: known(cpu),
        memory: filled(last.and_then(|look| look.memory)),
        disk: filled(last.and_then(|look| look.disk)),
        gpu: known(gpu),
        network: known(
            network
                .map(|(received, sent)| format!("{}/s in, {}/s out", bytes(received), bytes(sent))),
        ),
        looked: looked.unwrap_or_else(|| "never".to_owned()),
    }
}

/// Thousandths as whole hundredths. What is not nothing never reads as nothing.
fn whole(thousandths: u32) -> u32 {
    match thousandths {
        0 => 0,
        some => (some / 10).max(1),
    }
}

/// Such as `3.1 of 16.4 GB`.
fn of(its: Filled) -> String {
    let (used, total) = (bytes(its.used), bytes(its.total));
    let unit = |text: &str| text.split_once(' ').map(|(_, unit)| unit.to_owned());
    match (used.split_once(' '), unit(&total)) {
        (Some((number, one)), Some(two)) if one == two => format!("{number} of {total}"),
        _ => format!("{used} of {total}"),
    }
}

/// Each value that nobody could tell. Without a look one sentence says all of it.
pub(super) fn not_known(
    last: Option<&Look>,
    stretch: Option<&Stretch>,
    is_silent: bool,
) -> Vec<String> {
    let mut all = Vec::new();
    if is_silent {
        all.push("It gives no answer over ssh, so these numbers are old.".to_owned());
    }
    let Some(last) = last else {
        all.push("Nobody looked at it yet.".to_owned());
        return all;
    };
    let Some(stretch) = stretch else {
        all.push(
            "What its CPU and its network do is known after two looks in a row without a restart between them."
                .to_owned(),
        );
        return all;
    };
    let mut add = |is_known: bool, what: &str| {
        if !is_known {
            all.push(format!("It does not say {what}."));
        }
    };
    add(stretch.cpu.is_some(), "how busy its CPU is");
    add(last.memory.is_some(), "how much memory is in use");
    add(last.disk.is_some(), "how full its disk is");
    add(
        last.gpus.is_some(),
        "what its GPU does, or whether it has one",
    );
    add(stretch.net().is_some(), "what goes over its network");
    all
}
