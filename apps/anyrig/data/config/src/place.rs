//! Where each value stands in the file.

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

pub(crate) struct Value {
    /// The full key, such as `caps.day`.
    pub(crate) key: String,
    pub(crate) line: usize,
    /// The value, when it is a text.
    pub(crate) text: Option<String>,
}

/// The number of the line that holds the byte at `offset`, from 1.
pub(crate) fn line(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset.min(text.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

/// Every value of the file, lists taken apart, in the order of their keys.
pub(crate) fn values(text: &str, table: &DeTable<'_>) -> Vec<Value> {
    let mut out = Vec::new();
    walk_table(text, "", table, &mut out);
    out
}

fn walk_table(text: &str, prefix: &str, table: &DeTable<'_>, out: &mut Vec<Value>) {
    for (name, value) in table {
        let name = name.get_ref();
        let key = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}.{name}")
        };
        walk(text, &key, value, out);
    }
}

fn walk(text: &str, key: &str, value: &Spanned<DeValue<'_>>, out: &mut Vec<Value>) {
    match value.get_ref() {
        DeValue::Table(table) => walk_table(text, key, table, out),
        DeValue::Array(items) => {
            for item in items {
                walk(text, key, item, out);
            }
        }
        other => out.push(Value {
            key: key.to_owned(),
            line: line(text, value.span().start),
            text: other.as_str().map(str::to_owned),
        }),
    }
}
