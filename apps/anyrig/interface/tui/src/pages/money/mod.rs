//! The pages that ask about money. Every number and every sentence comes from the engine as it is.

pub(super) mod bill;
pub(super) mod credits;
pub(super) mod report;
pub(super) mod still;

use anyrig_types::{cause::Refusal, words::clean};

use super::Cx;
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item},
};

/// So many notices stand on the first page. The rest are on the pages that they are about.
const NOTICES: usize = 3;

/// What a person should know in time, such as a credit that expires.
pub(super) fn notices(cx: &Cx<'_>) -> Option<Block> {
    let all = &cx.snapshot.notices;
    if all.is_empty() {
        return None;
    }
    let some = all.iter().take(NOTICES);
    let mut items: Vec<_> = some
        .map(|one| Item::Words(format!("▲ {}", clean(&one.says)), Role::Warn))
        .collect();
    if all.len() > NOTICES {
        let more = all.len() - NOTICES;
        items.push(Item::Words(
            format!("{more} more stand under Spending, Credits."),
            Role::Dim,
        ));
    }
    Some(Block::Boxed(Boxed::new("Good to know", items)))
}

/// Why one account has no answer, in a line.
fn failed(account: &str, why: &Refusal) -> Item {
    let message = clean(why.message.trim_end_matches('.'));
    Item::Words(
        format!("▲ {}: {message}. {}", clean(account), clean(&why.fix)),
        Role::Bad,
    )
}

fn hours(seconds: u64) -> String {
    format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60)
}
