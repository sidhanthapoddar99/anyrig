//! The box of one setting: a value to type or to choose, or the question before a cap goes up.

use anyrig_config::Kind;
use anyrig_inventory::view::Limit;
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::{List, WIDTH};
use crate::{
    app::edit::{Edit, Stage, What},
    pages::{refused, settings::words},
    text,
    theme::{Role, Theme},
    widgets::Item,
};

pub(super) fn lines(edit: &Edit, limits: &[Limit], theme: Theme) -> (Vec<Item>, Option<List>) {
    let mut items = Vec::new();
    let mut list = None;
    match (&edit.what, edit.stage) {
        (_, Stage::Asking) => {
            items.push(Item::Words(
                edit.question(limits).unwrap_or_default(),
                Role::Text,
            ));
        }
        (What::Text(typed), _) => {
            let (before, after) = match edit.field.kind {
                Kind::Dollars => ("$ ", ""),
                _ => ("", " hours"),
            };
            let room = usize::from(WIDTH) - 14;
            let style = if edit.marked {
                theme.selected()
            } else {
                theme.bold()
            };
            items.push(Item::Line(Line::from(vec![
                Span::styled(before, theme.style(Role::Dim)),
                Span::styled(text::tail(typed, room), style),
                Span::styled("▏", theme.style(Role::Accent)),
                Span::styled(after, theme.style(Role::Dim)),
            ])));
            items.push(Item::Gap);
            items.push(Item::Words(takes(edit), Role::Dim));
        }
        (What::Pick { options, at }, _) => {
            list = Some(List {
                line: 0,
                first: 0,
                count: options.len(),
                at: Some(*at),
            });
            items.extend(options.iter().map(|option| {
                let sign = if *option == edit.old { "●" } else { "○" };
                let words = option_words(edit.field.kind, option);
                Item::Line(Line::styled(
                    format!("{sign} {words}"),
                    theme.style(Role::Text),
                ))
            }));
        }
        (What::Set(_), _) => {}
    }
    if edit.stage == Stage::Saving {
        items.push(Item::Words("Saving…".to_owned(), Role::Dim));
    }
    if let Some(refusal) = &edit.refusal {
        items.push(Item::Gap);
        items.extend(refused(refusal));
    }
    (items, list)
}

fn option_words(kind: Kind, option: &Value) -> String {
    match (kind, option) {
        (Kind::Account, Value::Null) => "none, so each start has to name one".to_owned(),
        _ => words(kind, option),
    }
}

/// What may be typed.
fn takes(edit: &Edit) -> String {
    match edit.field.kind {
        Kind::Dollars => "US dollars, such as 20 or 0.35. Leave it empty for no cap.".to_owned(),
        Kind::Hours { most } => {
            format!("A whole number from 1 to {most}. Leave it empty for anyrig's default.")
        }
        Kind::Minutes { least, most } => {
            format!("A whole number from {least} to {most}. Leave it empty for anyrig's default.")
        }
        _ => String::new(),
    }
}
