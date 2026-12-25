//! The boxes for a server: a value of its form, the whole start, more time, and its end.

use anyrig_actions::jobs::Job;
use anyrig_catalog::need::SHORT;
use anyrig_inventory::view::Limit;
use anyrig_types::{
    money::Usd,
    words::{clean, cost},
};
use ratatui::text::{Line, Span};

use super::{List, WIDTH};
use crate::{
    app::work::boxes::{Choose, Ending, Longer, Stage, Sure},
    pages::{refused, start},
    text,
    theme::{Role, Theme},
    widgets::Item,
};

/// The lines of a list. A box keeps them free, so it does not jump while somebody types.
const LIST: usize = 8;
/// How many servers that end stand there by name.
const MOST: usize = 8;
/// The facts of every extension. Those about the caps follow them.
const FACTS: [&str; 5] = [
    "Ends by itself",
    "New end",
    "Price",
    "It adds",
    "Most it can cost",
];

pub(super) fn typed(before: &'static str, words: &str, theme: Theme) -> Item {
    let room = usize::from(WIDTH) - 6 - text::width(before);
    Item::Line(Line::from(vec![
        Span::styled(before, theme.style(Role::Dim)),
        Span::styled(text::tail(words, room), theme.bold()),
        Span::styled("▏", theme.style(Role::Accent)),
    ]))
}

pub(super) fn choose(choose: &Choose, theme: Theme) -> (Vec<Item>, List) {
    let mut items = Vec::new();
    if let Some(words) = &choose.typed {
        items.push(typed("", words, theme));
        items.push(Item::Gap);
    }
    let shown = choose.shown();
    let rows = if choose.typed.is_some() {
        LIST
    } else {
        shown.len().min(LIST)
    };
    let last = choose.at.unwrap_or(0) + 1;
    let first = last.saturating_sub(rows);
    let list = List {
        line: items.len(),
        first,
        count: shown.len().saturating_sub(first).min(rows),
        at: choose.at,
    };
    let in_sight = shown.iter().skip(first).take(rows);
    items.extend(in_sight.map(|one| {
        Item::Line(Line::from(vec![
            Span::styled(clean(&one.value), theme.style(Role::Text)),
            Span::styled(clean(&one.beside), theme.style(Role::Dim)),
        ]))
    }));
    items.extend((list.count..rows).map(|_| Item::Gap));
    let below = shown.len().saturating_sub(first + list.count);
    if choose.typed.is_some() {
        let (says, role) = match &choose.refusal {
            _ if choose.waits_for.is_some() => ("Asking what there is…".to_owned(), Role::Dim),
            Some(why) => (
                format!("▲ {}. {}. Any type can be typed", why.message, why.fix),
                Role::Bad,
            ),
            None if let Some(Err(why)) = choose.need() => (format!("▲ {why}"), Role::Bad),
            None if shown.is_empty() && choose.need().is_some() => (
                "No type there is certain to have all of it.".to_owned(),
                Role::Dim,
            ),
            None if shown.is_empty() => (
                "The account has none with these letters there. Enter takes what is typed."
                    .to_owned(),
                Role::Dim,
            ),
            None if below > 0 => (format!("{below} more below"), Role::Dim),
            None => (
                format!("Letters of its name, or a need: {SHORT}"),
                Role::Dim,
            ),
        };
        items.push(Item::Kept(says, role, 2));
    } else if below > 0 {
        items.push(Item::Words(format!("{below} more below"), Role::Dim));
    }
    (items, list)
}

pub(super) fn sure(sure: &Sure) -> Vec<Item> {
    let facts = sure.quote.all.iter();
    let mut items: Vec<_> = facts
        .map(|fact| Item::Fact(fact.name, clean(&fact.value), Role::Text))
        .collect();
    items.push(Item::Gap);
    items.push(match sure.stage {
        Stage::Sent => Item::Words("Starting…".to_owned(), Role::Dim),
        _ => Item::Words(
            "This costs money from now until the end.".to_owned(),
            Role::Text,
        ),
    });
    items
}

pub(super) fn longer(longer: &Longer, limits: &[Limit], theme: Theme) -> Vec<Item> {
    let mut items = vec![typed("How much longer?  ", &longer.time, theme), Item::Gap];
    let role = if longer.ready().is_some() {
        Role::Text
    } else {
        Role::Dim
    };
    match &longer.quote {
        Some(quote) => {
            let facts = quote.facts.iter();
            items.extend(facts.map(|fact| Item::Fact(fact.name, clean(&fact.value), role)));
        }
        None => {
            items.extend(FACTS.map(|name| Item::Unknown(name, String::new())));
            let (account, project) = (longer.account.as_deref(), longer.project.as_deref());
            items.extend(start::caps(limits, account, project));
        }
    }
    items.push(Item::Gap);
    let (says, role) = match (longer.stage, &longer.wrong) {
        (Stage::Sent, _) => ("Asking for the later end…".to_owned(), Role::Dim),
        (Stage::Asking, _) => (format!("Let {} run until then?", longer.name), Role::Text),
        (Stage::Open, Some(wrong)) => (
            format!("▲ {}. {}", wrong.refusal.message, wrong.refusal.fix),
            Role::Bad,
        ),
        (Stage::Open, None) if longer.waits_for.is_some() => {
            ("Working it out…".to_owned(), Role::Dim)
        }
        (Stage::Open, None) => ("Such as 1h, 90m or 1h30m.".to_owned(), Role::Dim),
    };
    items.push(Item::Kept(says, role, 2));
    items
}

pub(super) fn ending(ending: &Ending, theme: Theme) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(quote) = &ending.quote {
        let several = quote.servers.len() > 1;
        for row in quote.servers.iter().take(MOST) {
            let about = format!("{} at {}", row.server_type, row.provider);
            let left = match row.time_left.as_str() {
                "not proved" | "not known" | "none" => format!("time left {}", row.time_left),
                left => format!("{left} left"),
            };
            let name = clean(&row.name);
            if several {
                // One line for each, so that the place to type stays in sight.
                items.push(Item::Line(Line::from(vec![
                    Span::styled(name, theme.style(Role::Accent)),
                    Span::styled(format!("  {left}, {about}"), theme.style(Role::Dim)),
                ])));
                continue;
            }
            items.push(Item::Words(name, Role::Accent));
            items.push(Item::Words(format!("{about}, {left}"), Role::Dim));
            items.push(Item::Words(row.id.to_string(), Role::Dim));
        }
        let more = quote.servers.len().saturating_sub(MOST);
        if more > 0 {
            items.push(Item::Words(
                format!("and {more} more that you picked"),
                Role::Dim,
            ));
        }
        items.push(Item::Gap);
        let lost = if several {
            "What is on them is lost when they end."
        } else {
            "What is on it is lost when it ends."
        };
        items.push(Item::Words(lost.to_owned(), Role::Text));
        items.push(Item::Words(format!("{}.", quote.asks), Role::Text));
        items.push(Item::Gap);
        items.push(typed("› ", &ending.typed, theme));
    } else if ending.refusal.is_none() {
        items.push(Item::Words("Looking it up…".to_owned(), Role::Dim));
    }
    if ending.stage == Stage::Sent {
        items.push(Item::Words("Ending…".to_owned(), Role::Dim));
    }
    if let Some(refusal) = &ending.refusal {
        items.push(Item::Gap);
        items.extend(refused(refusal));
    }
    items
}

pub(super) fn stop(title: &str) -> Vec<Item> {
    vec![
        Item::Words(format!("{} is at work.", clean(title)), Role::Text),
        Item::Words(
            "What it has started is ended, and what was on it is lost.".to_owned(),
            Role::Text,
        ),
    ]
}

pub(super) fn pay(price: Usd) -> Vec<Item> {
    let words = format!(
        "The providers charge up to {} for this question.",
        cost(price)
    );
    vec![Item::Words(words, Role::Text)]
}

pub(super) fn leave(jobs: &[Job]) -> Vec<Item> {
    let at_work = jobs.iter().filter(|job| job.state.is_at_work());
    let mut items: Vec<_> = at_work.map(|job| Item::Point(clean(&job.title))).collect();
    items.push(Item::Gap);
    items.push(Item::Words(
        "A start is stopped, and what it started is ended. The rest is finished first.".to_owned(),
        Role::Text,
    ));
    items
}
