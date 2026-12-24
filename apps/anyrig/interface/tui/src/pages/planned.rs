//! A page that is not built yet, drawn from its description as it will look, and locked.

use anyrig_pages::{Part, Plan, phase};
use ratatui::text::{Line, Span};

use crate::{
    text,
    theme::{Role, Theme},
    widgets::{Block, Boxed, Column, Item, Row, Table},
};

pub(super) fn blocks(plan: &Plan, theme: Theme) -> Vec<Block> {
    let mut says: Vec<_> = plan
        .says
        .iter()
        .map(|line| Item::Words((*line).to_owned(), Role::Text))
        .collect();
    says.push(Item::Gap);
    let when = format!(
        "◇ Not built yet. It comes in phase {}, {}. Below is how it will look.",
        plan.phase,
        phase(plan.phase)
    );
    says.push(Item::Words(when, Role::Dim));
    let mut blocks = vec![Block::Boxed(Boxed::new("What it will do", says))];
    blocks.extend(plan.parts.iter().map(|part| part_of(part, theme)));
    blocks
}

fn part_of(part: &Part, theme: Theme) -> Block {
    match part {
        Part::Table { title, columns } => {
            let columns = columns
                .iter()
                .zip(0_u8..)
                .map(|(head, at)| Column::new(head, 1, 40, at))
                .collect();
            let mut table = Table::new(format!("◇ {title}"), columns, "Nothing is here yet.");
            table.locked = true;
            Block::Table(table)
        }
        Part::Settings { title, rows } => {
            let rows = rows.iter().map(|row| {
                let value = row.starts.first().copied().unwrap_or_default();
                Item::Row(Row {
                    id: None,
                    name: row.name.to_owned(),
                    what: row.what,
                    value: Line::styled(starts(value), theme.style(Role::Dim)),
                })
            });
            boxed(title, "what each one starts with", rows.collect())
        }
        Part::Switches {
            title,
            columns,
            rows,
        } => {
            let widths: Vec<usize> = (0..columns.len())
                .map(|at| {
                    let cells = rows.iter().map(|row| text::width(&starts(row.starts[at])));
                    cells.fold(text::width(columns[at]), usize::max)
                })
                .collect();
            let line = |cells: Vec<String>| {
                let cells = cells.into_iter().zip(&widths);
                let spans = cells.map(|(cell, wide)| format!("  {cell:<wide$}"));
                Line::from(
                    spans
                        .map(|cell| Span::styled(cell, theme.style(Role::Dim)))
                        .collect::<Vec<_>>(),
                )
            };
            let head = Item::Row(Row {
                id: None,
                name: String::new(),
                what: "",
                value: line(columns.iter().map(|head| head.to_uppercase()).collect()),
            });
            let rows = rows.iter().map(|row| {
                Item::Row(Row {
                    id: None,
                    name: row.name.to_owned(),
                    what: row.what,
                    value: line(row.starts.iter().map(|value| starts(value)).collect()),
                })
            });
            boxed(title, "", std::iter::once(head).chain(rows).collect())
        }
        Part::Points { title, points } => {
            let points = points.iter().map(|point| Item::Point((*point).to_owned()));
            boxed(title, "", points.collect())
        }
    }
}

fn boxed(title: &str, note: &str, items: Vec<Item>) -> Block {
    Block::Boxed(Boxed::new(format!("◇ {title}"), items).note(note).locked())
}

/// A first value. A switch has its sign.
fn starts(value: &str) -> String {
    match value {
        "on" => "● on".to_owned(),
        "off" => "○ off".to_owned(),
        "never" => "– never".to_owned(),
        value => value.to_owned(),
    }
}
