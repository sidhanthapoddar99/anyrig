//! The settings that a screen can change, and every value that counts now.

use anyrig_config::Kind;
use anyrig_inventory::view::SettingView;
use anyrig_types::money::Usd;
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::{Cx, View, config_warning};
use crate::{
    text::clean,
    theme::{Role, Theme},
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Row, Table},
};

/// The groups about servers and money have a page of their own. Every other one stands under General.
const MONEY: [&str; 2] = ["defaults.", "caps."];

/// The defaults would stand here otherwise, and look like what the person chose.
const UNKNOWN: &str =
    "The file has an error. Until it is corrected, no setting can be shown or changed.";

fn page_of(key: &str) -> &'static str {
    if MONEY.iter().any(|table| key.starts_with(table)) {
        "limits"
    } else {
        "general"
    }
}

pub(super) fn fields(page: &str, cx: &Cx<'_>) -> View {
    if let Some(warning) = config_warning(cx, UNKNOWN) {
        return View::of(vec![warning]);
    }
    let all = &cx.snapshot.settings.fields;
    let mut blocks = Vec::new();
    let mut fields = all
        .iter()
        .filter(|setting| page_of(setting.field.key) == page)
        .peekable();
    while let Some(first) = fields.next() {
        let mut rows = vec![row(first, cx.theme)];
        while let Some(next) = fields.next_if(|next| next.field.group == first.field.group) {
            rows.push(row(next, cx.theme));
        }
        blocks.push(Block::Boxed(Boxed::new(first.field.group, rows)));
    }
    View::of(blocks)
}

fn row(setting: &SettingView, theme: Theme) -> Item {
    let words = words(setting.field.kind, &setting.value);
    let value = match setting.field.kind {
        Kind::Switch => {
            let on = setting.value == Value::Bool(true);
            let role = if on { Role::Good } else { Role::Dim };
            Line::styled(words, theme.style(role))
        }
        Kind::Choice { .. } => Line::from(vec![
            Span::styled("‹ ", theme.style(Role::Dim)),
            Span::styled(words, theme.style(Role::Accent)),
            Span::styled(" ›", theme.style(Role::Dim)),
        ]),
        Kind::Hours { .. } | Kind::Dollars | Kind::Account => {
            Line::styled(words, theme.style(Role::Accent))
        }
    };
    Item::Row(Row {
        id: Some(setting.field.key.to_owned()),
        name: setting.field.title.to_owned(),
        what: "",
        value,
    })
}

/// A value as a person says it.
pub(crate) fn words(kind: Kind, value: &Value) -> String {
    match (kind, value) {
        (Kind::Switch, Value::Bool(true)) => "● on".to_owned(),
        (Kind::Switch, Value::Bool(false)) => "○ off".to_owned(),
        (Kind::Dollars, Value::Null) => "no cap".to_owned(),
        (Kind::Dollars, Value::Number(_)) => value.as_u64().map_or_else(
            || value.to_string(),
            |micros| Usd::from_micros(micros).to_string(),
        ),
        (Kind::Hours { .. }, Value::Number(hours)) => match hours.as_u64() {
            Some(1) => "1 hour".to_owned(),
            _ => format!("{hours} hours"),
        },
        (_, Value::Null) => "none".to_owned(),
        (_, Value::String(text)) => clean(text),
        (_, value) => value.to_string(),
    }
}

/// What stands below the rows about the selected one.
pub(crate) fn about(key: &str, cx: &Cx<'_>) -> Option<Block> {
    let mut fields = cx.snapshot.settings.fields.iter();
    let setting = fields.find(|setting| setting.field.key == key)?;
    let from = match setting.line {
        Some(line) => format!("line {line} of {}", clean(&cx.snapshot.settings.file)),
        None => "anyrig's default, because the file does not name it".to_owned(),
    };
    let default = words(setting.field.kind, &setting.default);
    let items = vec![
        Item::Words(setting.field.what.to_owned(), Role::Text),
        Item::Fact("Default", default, Role::Text),
        Item::Fact("Now from", from, Role::Text),
    ];
    Some(Block::Boxed(
        Boxed::new(setting.field.title, items).note(setting.field.key),
    ))
}

pub(super) fn in_force(cx: &Cx<'_>) -> View {
    if let Some(warning) = config_warning(cx, UNKNOWN) {
        return View::of(vec![warning]);
    }
    let columns = vec![
        Column::new("Setting", 18, 40, 0),
        Column::new("Value", 12, 60, 0),
        Column::new("Comes from", 12, 18, 0),
    ];
    let entries = cx.snapshot.settings.in_force.iter().map(|setting| {
        let value = match &setting.value {
            Value::Null => Cell::missing("not set"),
            Value::Number(_) if setting.money => {
                let words = words(Kind::Dollars, &setting.value);
                Cell::words(&words, Role::Accent)
            }
            Value::String(text) => Cell::words(text, Role::Accent),
            value => Cell::words(&value.to_string(), Role::Accent),
        };
        let from = match setting.line {
            Some(line) => Cell::words(&format!("line {line}"), Role::Text),
            None => Cell::words("the default", Role::Dim),
        };
        Entry {
            id: format!("value:{}", setting.key),
            cells: vec![Cell::words(&setting.key, Role::Text), value, from],
            also: String::new(),
        }
    });
    let file = clean(&cx.snapshot.settings.file);
    let table = Table::new(
        "Every value that counts now",
        columns,
        "There is no setting.",
    )
    .entries(entries.collect());
    let words = vec![Item::Fact("The file", file, Role::Text)];
    let mut view = View::table(table, cx, vec![Block::Boxed(Boxed::new("", words))]);
    view.beside = false;
    view
}

/// The longest form of a price is no use in a setting, so an amount is written as it was typed.
pub(crate) fn typed(kind: Kind, value: &Value) -> String {
    match (kind, value) {
        (Kind::Dollars, Value::Number(_)) => words(kind, value).trim_start_matches('$').to_owned(),
        (_, Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// The sentence after a change.
pub(crate) fn changed(setting: &SettingView) -> String {
    format!(
        "Saved. {} is now: {}",
        setting.field.title,
        words(setting.field.kind, &setting.value)
    )
}
