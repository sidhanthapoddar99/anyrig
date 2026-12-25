//! What it cost, and how much of each cap is taken.

use anyrig_inventory::view::{Limit, Share, Span, UnitsLimit};
use anyrig_types::words::{self, clean};
use ratatui::text::{Line, Span as Words};

use super::{Cx, View, config_error, config_warning, sum};
use crate::{
    theme::{Role, Theme},
    widgets::{
        Block, Boxed, Cell, Chart, Column, Entry, FREE, Item, Parts, SET_ASIDE, Table, Tile, USED,
        bar,
    },
};

const LEAST: &str = "The cost of some server cannot be told, so these are the least it can be.";
const LABEL: usize = 16;

pub(super) fn cost(cx: &Cx<'_>) -> View {
    let spending = &cx.snapshot.spending;
    let theme = cx.theme;
    let tile = |title, amount, words| tile_of(title, sum(amount, spending.at_least), words, theme);
    let per_hour = Tile::words(
        "Now",
        Line::styled(super::per_hour(cx), theme.bold()),
        Line::styled("all open servers", theme.style(Role::Dim)),
    );
    let tiles = vec![
        tile("Today", spending.today, "since midnight"),
        tile("This month", spending.month, "since the first"),
        per_hour,
        tile_of(
            "Set aside",
            sum(spending.still_reserved, spending.open_at_least),
            "and not spent yet",
            theme,
        ),
    ];
    let shares =
        |id, title, shares: &[Share], none| Block::Table(share_table(id, title, shares, none, cx));
    let mut blocks = vec![Block::Tiles(tiles)];
    if spending.at_least {
        let words = vec![Item::Words(format!("▲ {LEAST}"), Role::Warn)];
        blocks.push(Block::Boxed(Boxed::new("", words)));
    }
    blocks.push(chart(cx));
    blocks.push(Block::Pair(Box::new([
        shares(
            "account",
            "By account, this month",
            &spending.by_account,
            "no account",
        ),
        shares(
            "project",
            "By project, this month",
            &spending.by_project,
            "no project",
        ),
    ])));
    View::of(blocks)
}

fn tile_of(title: &'static str, amount: String, words: &'static str, theme: Theme) -> Tile {
    Tile::words(
        title,
        Line::styled(amount, theme.bold()),
        Line::styled(words, theme.style(Role::Dim)),
    )
}

/// The last 30 days, each from midnight to midnight.
pub(super) fn chart(cx: &Cx<'_>) -> Block {
    let spending = &cx.snapshot.spending;
    let days = spending.days.iter().map(|day| {
        let name = day.date.parse::<jiff::civil::Date>();
        let name = name.map_or_else(
            |_| anyrig_types::words::clean(&day.date),
            |date| date.strftime("%-d %b").to_string(),
        );
        (name, day.cost)
    });
    Block::Chart(Chart {
        title: "Cost per day",
        note: format!("30 days, {}", spending.zone),
        days: days.collect(),
    })
}

fn share_table(id: &str, title: &'static str, shares: &[Share], none: &str, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Name", 10, 30, 0),
        Column::new("Servers", 7, 7, 2).right(),
        Column::new("Time", 9, 9, 1).right(),
        Column::new("Cost", 12, 24, 0).right(),
    ];
    let entries = shares.iter().map(|share| {
        let time =
            jiff::SignedDuration::from_secs(i64::try_from(share.seconds).unwrap_or(i64::MAX));
        let name = if share.name.is_empty() {
            Cell::missing(none)
        } else {
            Cell::words(&share.name, Role::Text)
        };
        Entry {
            id: format!("{id}:{}", share.name),
            cells: vec![
                name,
                Cell::number(share.servers.to_string(), share.servers as i128, Role::Dim),
                Cell::number(words::span(time), share.seconds, Role::Dim),
                Cell::number(words::cost(share.cost), share.cost.micros(), Role::Text),
            ],
            also: Vec::new(),
        }
    });
    Table::new(title, columns, "Nothing was spent this month.")
        .entries(entries.collect())
        .still()
        .note(cx.times.month(cx.now))
}

pub(super) fn limits(cx: &Cx<'_>) -> View {
    if let Some(warning) = config_warning(cx, "Your caps are in that file, so they are not known.")
    {
        return View::of(vec![warning]);
    }
    let mut blocks = Vec::new();
    let mut limits = cx.snapshot.limits.iter().peekable();
    while let Some(first) = limits.next() {
        let mut both = vec![first];
        while let Some(next) = limits
            .next_if(|next| (&next.account, &next.project) == (&first.account, &first.project))
        {
            both.push(next);
        }
        blocks.push(whose(&both, cx.theme));
    }
    blocks.extend(cx.snapshot.units.iter().map(units));
    let words = [
        "A day is the last 24 hours, so a new day gives no new money at midnight. A month begins on the first.",
        "Set aside is what the open servers can still cost until they end. A new server has to fit into what is left.",
        "Change the caps for all accounts under Settings, Defaults and caps. Change those of one account in the file: day, month and units in its table.",
    ];
    let words = words.map(|line| Item::Point(line.to_owned()));
    blocks.push(Block::Boxed(Boxed::new("How caps count", words.into())));
    View::of(blocks)
}

/// The cap in an account's own unit. It stands beside the caps in dollars and never replaces them.
fn units(limit: &UnitsLimit) -> Block {
    let unit = clean(limit.unit.as_deref().unwrap_or("units"));
    let least = if limit.at_least { "at least " } else { "" };
    let mut items = vec![
        Item::Fact(
            "Cap",
            limit.cap.as_ref().map_or_else(
                || "no cap".to_owned(),
                |cap| format!("{cap} {unit} a month"),
            ),
            Role::Text,
        ),
        Item::Fact("Used", format!("{least}{}", limit.used), Role::Text),
        Item::Fact(
            "Set aside",
            format!("{least}{}", limit.reserved),
            Role::Text,
        ),
    ];
    if limit.cap.is_some() {
        items.push(match limit.left.as_deref() {
            Some("0") => Item::Fact(
                "Left",
                "nothing, so no server can start".to_owned(),
                Role::Bad,
            ),
            Some(left) => Item::Fact("Left", left.to_owned(), Role::Text),
            None => Item::Fact(
                "Left",
                "cannot be told, because a server hides what it used".to_owned(),
                Role::Warn,
            ),
        });
    }
    let title = format!("Account {}, in {unit}", clean(&limit.account));
    Block::Boxed(Boxed::new(title, items))
}

/// The caps of one account, or of all together.
pub(super) fn whose(limits: &[&Limit], theme: Theme) -> Block {
    let mut items = Vec::new();
    for limit in limits {
        if !items.is_empty() {
            items.push(Item::Gap);
        }
        let name = match limit.span {
            Span::Day => "Last 24 hours",
            Span::Month => "This month",
        };
        items.push(Item::Line(against(name, limit, theme)));
        if let Some(parts) = parts_of(limit) {
            items.push(Item::Line(bar(parts, 60, theme)));
        }
        items.push(Item::Fact(
            "Spent",
            format!("{USED} {}", sum(limit.used, limit.at_least)),
            Role::Text,
        ));
        items.push(Item::Fact(
            "Set aside",
            format!("{SET_ASIDE} {}", sum(limit.reserved, limit.at_least)),
            Role::Text,
        ));
        if limit.cap.is_some() {
            let (left, role) = left(limit);
            items.push(Item::Fact("Left", left, role));
        }
    }
    let clean = anyrig_types::words::clean;
    let first = limits.first();
    let title = match first.map(|limit| (limit.project.as_deref(), limit.account.as_deref())) {
        Some((Some(name), _)) => format!("Project {}", clean(name)),
        Some((None, Some(name))) => format!("Account {}", clean(name)),
        _ => "All accounts together".to_owned(),
    };
    Block::Boxed(Boxed::new(title, items))
}

fn against(name: &str, limit: &Limit, theme: Theme) -> Line<'static> {
    let cap = limit
        .cap
        .map_or_else(|| "no cap".to_owned(), |cap| format!("cap {cap}"));
    let mut words = vec![
        Words::styled(format!("{name:<LABEL$}"), theme.bold()),
        Words::styled(cap, theme.style(Role::Text)),
    ];
    if let Some((says, role)) = parts_of(limit).and_then(Parts::warning) {
        words.push(Words::styled(format!("   ▲ {says}"), theme.style(role)));
    }
    Line::from(words)
}

fn left(limit: &Limit) -> (String, Role) {
    match limit.left {
        Some(left) if left.micros() == 0 => {
            ("nothing, so no server can start".to_owned(), Role::Bad)
        }
        Some(left) => (format!("{FREE} {}", words::left(left)), Role::Text),
        None => (
            "cannot be told, because the cost of some server is not known".to_owned(),
            Role::Warn,
        ),
    }
}

/// How much of the cap is used and set aside. Nothing without a cap. It is whole only when nothing at all
/// is left.
pub(crate) fn parts_of(limit: &Limit) -> Option<Parts> {
    let cap = u128::from(limit.cap?.micros()).max(1);
    let part = |amount: u128| {
        let most = if amount < cap {
            999
        } else {
            u128::from(u16::MAX)
        };
        let part = (amount * 1000).div_ceil(cap).min(most);
        u16::try_from(part).unwrap_or(u16::MAX)
    };
    let used = u128::from(limit.used.micros());
    let both = part(used + u128::from(limit.reserved.micros()));
    let used = part(used);
    Some(Parts {
        used,
        set_aside: both - used,
    })
}

/// The cap that all accounts share for this time.
pub(crate) fn shared<'a>(cx: &Cx<'a>, span: Span) -> Option<&'a Limit> {
    let mut limits = cx.snapshot.limits.iter();
    limits.find(|limit| limit.account.is_none() && limit.project.is_none() && limit.span == span)
}

/// What is used, and of which cap: `$12.31 of $40.00`. A cap that cannot be read is not "no cap".
pub(crate) fn of_cap(limit: &Limit, cx: &Cx<'_>) -> (String, String) {
    let used = sum(limit.used, limit.at_least);
    let cap = match limit.cap {
        Some(cap) => format!("of {cap}"),
        None if config_error(cx).is_some() => "cap not known".to_owned(),
        None => "no cap".to_owned(),
    };
    (used, cap)
}

/// The shortest that can be said of a cap: what is left and of which cap, or what is spent when that is all
/// there is to know.
pub(crate) fn shortly(limit: &Limit, cx: &Cx<'_>) -> (String, String) {
    if let (Some(left), Some(cap)) = (limit.left, limit.cap) {
        return (format!("{} left", words::left(left)), format!("of {cap}"));
    }
    // The words "at least" have no room beside a name.
    let sign = if limit.at_least { "≥ " } else { "" };
    let spent = format!("{sign}{}", words::cost(limit.used));
    let (_, cap) = of_cap(limit, cx);
    let gap = if limit.cap.is_some() { " " } else { ", " };
    (spent, format!("spent{gap}{cap}"))
}

#[cfg(test)]
mod tests {
    use anyrig_types::money::Usd;

    use super::*;

    #[test]
    fn it_says_no_room_left_only_when_nothing_is_left() {
        let says = |used, reserved| {
            let limit = Limit {
                account: None,
                project: None,
                span: Span::Day,
                cap: Some(Usd::from_micros(10_000_000)),
                used: Usd::from_micros(used),
                reserved: Usd::from_micros(reserved),
                left: None,
                at_least: false,
            };
            parts_of(&limit)
                .and_then(Parts::warning)
                .map(|(words, _)| words)
        };
        assert_eq!(says(2_000_000, 5_900_000), None);
        assert_eq!(says(2_000_000, 6_000_000), Some("nearly full"));
        assert_eq!(says(2_000_001, 7_999_998), Some("nearly full"));
        assert_eq!(says(9_999_999, 0), Some("nearly full"));
        assert_eq!(says(2_000_000, 8_000_000), Some("no room left"));
        assert_eq!(says(u64::MAX, u64::MAX), Some("no room left"));
    }
}
