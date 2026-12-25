//! The box that keeps something longer or deletes it.

use anyrig_types::words::clean;

use super::work::typed;
use crate::{
    app::work::{boxes::Stage, kept::KeptBox},
    pages::refused,
    theme::{Role, Theme},
    widgets::Item,
};

pub(super) fn title(its: &KeptBox) -> String {
    let verb = if its.deletes { "Delete" } else { "Keep" };
    let end = if its.deletes { "" } else { " longer" };
    format!("{verb} {} {}{end}", its.what.word(), its.name)
}

pub(super) fn lines(its: &KeptBox, theme: Theme) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(quote) = &its.quote {
        for fact in &quote.facts {
            // One line for each, with its name before it, because the names come from the engine.
            let words = format!("{}: {}", clean(&fact.name), clean(&fact.value));
            items.push(Item::Words(words, Role::Text));
        }
        items.push(Item::Gap);
    }
    if its.waits_for.is_some() {
        items.push(Item::Words("Looking it up…".to_owned(), Role::Dim));
    }
    let word = its.quote.as_ref().and_then(|quote| quote.word.as_ref());
    match (its.deletes, word) {
        (true, Some(word)) => {
            let asks = format!(
                "Nobody can bring it back. Type {} to delete it.",
                clean(word)
            );
            items.push(Item::Words(asks, Role::Text));
        }
        (true, None) => {}
        (false, _) => items.push(Item::Words(
            "For how many days from now? Such as 30.".to_owned(),
            Role::Text,
        )),
    }
    if !its.deletes || word.is_some() {
        items.push(typed("› ", &its.typed, theme));
    }
    if its.stage == Stage::Asking {
        items.push(Item::Gap);
        items.push(Item::Words(
            "It goes on costing money until then.".to_owned(),
            Role::Text,
        ));
    }
    if its.stage == Stage::Sent {
        items.push(Item::Words("Sent…".to_owned(), Role::Dim));
    }
    if let Some(why) = &its.refusal {
        items.push(Item::Gap);
        items.extend(refused(why));
    }
    items
}
