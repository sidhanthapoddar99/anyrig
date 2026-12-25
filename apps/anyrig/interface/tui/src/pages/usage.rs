//! How busy the servers are, and what a run used. Every number and every word comes from the engine as it
//! stands there. An idle server gets the command that ends it as a text, and no key of this page ends one.

use anyrig_inventory::view::RunView;
use anyrig_types::{
    money::Usd,
    words::{clean, span},
};
use anyrig_usage::{
    advice::Advice,
    ask::not_listed,
    view::{HourView, Is, RunReport, ServerUse, ServersUse},
};
use jiff::{SignedDuration, Timestamp};
use ratatui::text::{Line, Span};

use super::{Cx, View, own_servers, refused};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const HOURS: i64 = 24;
const HOUR: i64 = 3600;
const EIGHTHS: [&str; 9] = ["▁", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

pub(super) fn servers(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.usage;
    let mut items = vec![Item::Words(
        "Which servers do nothing. anyrig only says so, and never ends one for it. r looks at them now."
            .to_owned(),
        Role::Dim,
    )];
    if look.waits() && look.said.is_none() {
        items.push(Item::Words(
            "Reading what was seen.".to_owned(),
            Role::Accent,
        ));
    }
    if let Some(why) = &look.refusal {
        items.extend(refused(why));
    }
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    items.extend(about(all));
    View::table(table(all), cx, vec![Block::Boxed(Boxed::new("", items))])
}

fn about(all: &ServersUse) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(price) = &all.idle_price {
        let words = format!("The idle ones cost {price} together.");
        items.push(Item::Words(words, Role::Warn));
    }
    let minutes = all.idle_minutes;
    items.push(Item::Words(
        if all.watch {
            format!(
                "Idle is a server that did nothing for {minutes} minutes. The settings change that."
            )
        } else {
            "Nobody watches by itself, because usage.watch is off.".to_owned()
        },
        Role::Dim,
    ));
    if let Some(hint) = &all.hint {
        items.push(Item::Words(hint.clone(), Role::Text));
    }
    items
}

const fn role(is: Is) -> Role {
    match is {
        Is::Busy => Role::Good,
        Is::Idle => Role::Warn,
        // It does what it was started for, and it costs.
        Is::Waiting => Role::Info,
        Is::NotKnown => Role::Dim,
    }
}

fn table(all: &ServersUse) -> Table {
    let columns = vec![
        Column::new("Use", 18, 24, 0),
        Column::new("Name", 10, 30, 0),
        Column::new("CPU", 10, 16, 0),
        Column::new("Memory", 12, 18, 1),
        Column::new("GPU", 10, 26, 2),
        Column::new("Disk", 12, 18, 5),
        Column::new("Network", 16, 28, 4),
        Column::new("Per hour", 12, 24, 3).right(),
        Column::new("Looked", 10, 12, 6).right(),
    ];
    let percent = |its: Option<f64>, words: &str| match its {
        // In tenths, because a cell is sorted by a whole number.
        Some(share) => Cell::number(clean(words), tenths(share), Role::Text),
        None => Cell::missing(words),
    };
    let entry = |one: &ServerUse| {
        let words = &one.words;
        let idle = one
            .stands
            .idle_since
            .map_or(0, |since| all.read_at.duration_since(since).as_secs());
        Entry {
            id: if one.is_own {
                own_servers::row_of(&one.name)
            } else {
                one.server.to_string()
            },
            cells: vec![
                Cell::number(one.stands.word.clone(), idle, role(one.stands.is)),
                Cell::words(&one.name, Role::Accent),
                percent(one.cpu_percent, &words.cpu),
                Cell::words(&words.memory, Role::Text),
                percent(one.gpu_percent, &words.gpu),
                Cell::words(&words.disk, Role::Dim),
                Cell::words(&words.network, Role::Dim),
                Cell::number(
                    one.price.clone(),
                    one.price_per_hour.map_or(0, Usd::micros),
                    Role::Dim,
                ),
                Cell::words(&words.looked, Role::Dim),
            ],
            also: vec![
                ("record", one.server.to_string()),
                (
                    "type",
                    one.server_type
                        .clone()
                        .unwrap_or_else(|| "your own".to_owned()),
                ),
            ],
        }
    };
    let entries = all.servers.iter().map(entry).collect();
    Table::new("Use", columns, "No server is open.").entries(entries)
}

fn tenths(share: f64) -> i128 {
    // A percent has one decimal, so nothing is lost here.
    format!("{:.0}", share * 10.0).parse().unwrap_or_default()
}

/// What is known of the use of this server, for its own page. Nothing before the answer is here.
pub(super) fn of_server(id: &str, cx: &Cx<'_>) -> Vec<Block> {
    let Some((all, _)) = &cx.desk.looks.usage.said else {
        return Vec::new();
    };
    let Some(one) = all.servers.iter().find(|one| one.server.as_str() == id) else {
        return Vec::new();
    };
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let mut items = vec![Item::Words(one.stands.word.clone(), role(one.stands.is))];
    if let Some(why) = &one.stands.why {
        items.push(Item::Words(format!("Because {why}."), Role::Dim));
    }
    if let Some((cost, fix)) = one.idle_cost_words.as_ref().zip(one.stands.fix.as_ref()) {
        let words = format!("It cost {cost} meanwhile. End it: {}", clean(fix));
        items.push(Item::Words(words, Role::Text));
    }
    if let Some(since) = one.silent_since {
        let why = one.silent_why.as_deref().unwrap_or_default();
        let words = format!("No answer since {}. {}", cx.times.whole(since), clean(why));
        items.push(Item::Words(words, Role::Warn));
    }
    items.push(Item::Gap);
    items.extend([
        fact("CPU", &one.words.cpu),
        fact("Memory", &one.words.memory),
        fact("Disk", &one.words.disk),
        fact("GPU", &one.words.gpu),
        fact("Network", &one.words.network),
        fact("Looked", &one.words.looked),
    ]);
    let not_known = one.not_known.iter();
    items.extend(not_known.map(|what| Item::Words(what.clone(), Role::Dim)));
    let mut blocks = vec![Block::Boxed(Boxed::new("Use", items))];
    if !one.hours.is_empty() {
        blocks.push(Block::Boxed(Boxed::new(
            "The last 24 hours",
            lines(&one.hours, all.read_at, cx),
        )));
        blocks.push(Block::Table(hours(&one.hours, cx)));
    }
    blocks
}

/// One line of blocks for each value, one block for each hour. An hour that nobody saw is an empty place.
fn lines(hours: &[HourView], now: Timestamp, cx: &Cx<'_>) -> Vec<Item> {
    type Share = fn(&HourView) -> Option<(f64, &str)>;
    let rows: [(&str, Share); 3] = [
        ("CPU", |one| Some((one.cpu_percent?, &one.words.cpu))),
        ("Memory", |one| {
            Some((one.memory_percent?, &one.words.memory))
        }),
        ("GPU", |one| Some((one.gpu_percent?, &one.words.gpu))),
    ];
    let first = now.as_second().div_euclid(HOUR) - (HOURS - 1);
    let mut items: Vec<_> = rows
        .iter()
        .filter(|(_, of)| hours.iter().any(|one| of(one).is_some()))
        .map(|(name, of)| {
            let values: Vec<_> = (first..first + HOURS)
                .map(|at| {
                    let mut its = hours.iter();
                    its.find(|one| one.hour.as_second() == at * HOUR)
                        .and_then(of)
                })
                .collect();
            let bars = values.iter().map(|one| bar(one.map(|(share, _)| share)));
            let bars: String = bars.map(|bar| bar.repeat(2)).collect();
            let most = values.iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0));
            let most = most.map_or("not known", |(_, words)| words);
            Item::Line(Line::from(vec![
                Span::styled(format!("{name:<8}"), cx.theme.style(Role::Dim)),
                Span::styled(bars, cx.theme.style(Role::Bar)),
                Span::styled(
                    format!("  at most {most} in an hour"),
                    cx.theme.style(Role::Text),
                ),
            ]))
        })
        .collect();
    items.push(Item::Words(
        "From 0 to 100 percent, the mean of each hour. An empty place is an hour that nobody saw."
            .to_owned(),
        Role::Dim,
    ));
    items
}

fn bar(share: Option<f64>) -> &'static str {
    let Some(share) = share else {
        return " ";
    };
    let at = usize::try_from(tenths(share) * 8 / 1000).unwrap_or_default();
    EIGHTHS[at.min(8)]
}

/// The same as numbers, for reading and for copying.
fn hours(hours: &[HourView], cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Hour", 14, 18, 0),
        Column::new("CPU", 9, 9, 0).right(),
        Column::new("Memory", 9, 9, 0).right(),
        Column::new("GPU", 9, 9, 1).right(),
        Column::new("Idle", 7, 8, 2).right(),
        Column::new("Seen", 7, 8, 3).right(),
    ];
    let share = |its: Option<f64>, words: &str| match its {
        Some(share) => Cell::number(words.to_owned(), tenths(share), Role::Text),
        None => Cell::missing(words),
    };
    let time = |seconds: u32| {
        let words = span(SignedDuration::from_secs(seconds.into()));
        Cell::number(words, seconds, Role::Dim)
    };
    let entries = hours.iter().rev().map(|one| Entry {
        id: format!("hour:{}", one.hour.as_second()),
        cells: vec![
            Cell::words(&cx.times.when(one.hour, cx.now), Role::Dim),
            share(one.cpu_percent, &one.words.cpu),
            share(one.memory_percent, &one.words.memory),
            share(one.gpu_percent, &one.words.gpu),
            time(one.idle_seconds),
            time(one.seconds_seen),
        ],
        also: Vec::new(),
    });
    Table::new("Hour by hour", columns, "Nobody looked yet.")
        .entries(entries.collect())
        .still()
}

/// What this run used, for its own page. Nothing before the answer is here.
pub(super) fn of_run(run: &RunView, cx: &Cx<'_>) -> Vec<Block> {
    let Some((all, _)) = &cx.desk.looks.runs.said else {
        return Vec::new();
    };
    let one = all.iter().find(|one| one.run == run.id);
    let items = one.map_or_else(|| vec![Item::Words(not_listed(run), Role::Dim)], used);
    vec![Block::Boxed(Boxed::new("What it used", items))]
}

fn used(one: &RunReport) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(advice) = &one.advice {
        items.extend(advised(advice, one));
        items.push(Item::Gap);
    }
    let facts = one.facts.iter();
    items.extend(facts.map(|fact| Item::Fact(fact.name, clean(&fact.value), Role::Text)));
    items
}

fn advised(advice: &Advice, one: &RunReport) -> Vec<Item> {
    let mut items = vec![Item::Words(clean(&advice.text), Role::Text)];
    if advice.offer.is_none()
        && let Some(need) = &advice.need
    {
        let words = format!(
            "With today's prices: anyrig usage {} --look. What fits: anyrig types --need {need}",
            one.run
        );
        items.push(Item::Words(words, Role::Dim));
    }
    items
}
