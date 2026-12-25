//! The pages that ask about money. Every number and every sentence comes from the engine as it is.

pub(super) mod bill;
pub(super) mod credits;
pub(super) mod report;
pub(super) mod still;

use anyrig_types::{cause::Refusal, words::clean};

use crate::{theme::Role, widgets::Item};

/// Why one account has no answer, in a line.
fn failed(account: &str, why: &Refusal) -> Item {
    let message = clean(why.message.trim_end_matches('.'));
    Item::Words(
        format!("▲ {}: {message}. {}", clean(account), clean(&why.fix)),
        Role::Bad,
    )
}
