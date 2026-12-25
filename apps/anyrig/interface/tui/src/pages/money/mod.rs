//! The pages that ask about money. Every number and every sentence comes from the engine as it is.

pub(super) mod bill;
pub(super) mod credits;
pub(super) mod report;
pub(super) mod still;

use anyrig_types::{
    cause::{Cause, Refusal},
    words::clean,
};

use crate::{theme::Role, widgets::Item};

/// Which accounts have no answer and why, in one paragraph for each kind of reason. `head` says what is not known.
/// What a provider cannot do is no mistake of the person, so it is a quiet note.
fn failed<'a>(head: &str, all: impl Iterator<Item = (&'a str, &'a Refusal)>) -> Vec<Item> {
    let mut kinds: Vec<(Cause, Vec<(&str, &Refusal)>)> = Vec::new();
    for (account, why) in all {
        match kinds.iter_mut().find(|(cause, _)| *cause == why.cause) {
            Some((_, its)) => its.push((account, why)),
            None => kinds.push((why.cause, vec![(account, why)])),
        }
    }
    let paragraph = |(cause, its): (Cause, Vec<(&str, &Refusal)>)| {
        let (mark, role) = match cause {
            Cause::Unsupported => ("", Role::Dim),
            _ => ("▲ ", Role::Bad),
        };
        let mut text = format!("{mark}{head}.");
        for (account, why) in &its {
            let message = clean(why.message.trim_end_matches('.'));
            text += &format!(" {}: {message}.", clean(account));
        }
        let mut fixes: Vec<_> = its.iter().map(|(_, why)| clean(&why.fix)).collect();
        fixes.dedup();
        text += &format!(" {}", fixes.join(". "));
        Item::Words(text, role)
    };
    kinds.into_iter().map(paragraph).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_told_once_for_each_account_and_only_a_failure_is_loud() {
        let cannot = |title: &str| {
            let message = format!("anyrig cannot use {title} yet");
            Refusal::new(Cause::Unsupported, message, "Update anyrig")
        };
        let (vast, akash) = (cannot("Vast.ai"), cannot("Akash"));
        let silent = Refusal::new(Cause::Unreachable, "No answer came.", "Try again");
        let all = [("gpu", &vast), ("main", &silent), ("spare", &akash)];
        let said = failed("No answer about credit", all.into_iter());
        let words = said.iter().map(|item| match item {
            Item::Words(words, role) => (words.as_str(), *role),
            _ => panic!("only words"),
        });
        assert_eq!(
            words.collect::<Vec<_>>(),
            [
                (
                    "No answer about credit. gpu: anyrig cannot use Vast.ai yet. spare: anyrig cannot use Akash yet. \
                     Update anyrig",
                    Role::Dim
                ),
                (
                    "▲ No answer about credit. main: No answer came. Try again",
                    Role::Bad
                ),
            ]
        );
    }
}
