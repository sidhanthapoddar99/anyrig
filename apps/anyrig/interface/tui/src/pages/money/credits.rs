//! What each account has left, and until when.

use anyrig_money::{AccountCredits, CreditState, CreditView};
use anyrig_types::words::{clean, hours};

use super::failed;
use crate::{
    pages::{Cx, Details, View, asked},
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const CREDIT: &str = "credit:";

fn id(its: &AccountCredits, one: &CreditView) -> String {
    format!("{CREDIT}{}/{}", its.account, one.id)
}

pub(in crate::pages) fn credits(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.credits;
    let mut items = vec![Item::Words(
        "A credit opens no room under a cap: what a server costs counts there also when a credit pays."
            .to_owned(),
        Role::Dim,
    )];
    items.extend(asked(look, "Asking your accounts what they have left.", cx));
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    for warning in &all.warnings {
        items.push(Item::Words(format!("▲ {}", clean(warning)), Role::Warn));
    }
    for its in &all.accounts {
        if !its.says.is_empty() {
            let words = format!("{}: {}", clean(&its.account), clean(&its.says));
            items.push(Item::Words(words, Role::Dim));
        }
    }
    let problems = all.accounts.iter();
    let problems = problems.filter_map(|its| Some((its.account.as_str(), its.problem.as_ref()?)));
    items.extend(failed("No answer about credit", problems));
    let columns = vec![
        Column::new("Credit", 12, 28, 0),
        Column::new("Left", 14, 58, 0),
        Column::new("Expires", 10, 34, 0),
        Column::new("Lasts", 8, 10, 2).right(),
        Column::new("Account", 7, 18, 3),
        Column::new("From", 8, 16, 4),
    ];
    let entries = all
        .accounts
        .iter()
        .flat_map(|its| its.credits.iter().map(move |one| entry(its, one)));
    let table = Table::new("Credits", columns, "No credit is known.").entries(entries.collect());
    let how = "Type one in that a provider does not tell: anyrig credits add --account <name> --name \
               <text> --amount 300 --expires 2027-03-31. Take it away again: anyrig credits remove <id>";
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
            Block::Boxed(Boxed::new(
                "Your own",
                vec![Item::Words(how.to_owned(), Role::Dim)],
            )),
        ],
        beside: true,
    }
}

/// The rate stands in the same words as the dollars that it makes.
fn left(one: &CreditView) -> String {
    let at_most = if one.at_most { "at most " } else { "" };
    format!("{at_most}{}", one.left.text())
}

fn entry(its: &AccountCredits, one: &CreditView) -> Entry {
    let is_live = one.state == CreditState::Live;
    let role = if is_live { Role::Text } else { Role::Dim };
    let expires = if is_live {
        one.expires_text.clone()
    } else {
        format!("{}, {}", one.state.word(), one.expires_text)
    };
    Entry {
        id: id(its, one),
        cells: vec![
            Cell::words(&one.name, Role::Accent),
            Cell::words(&left(one), role),
            match one.expires {
                Some(at) => Cell::number(expires, at.as_second(), role),
                None => Cell::words(&expires, Role::Dim),
            },
            match one.lasts_seconds {
                Some(seconds) => Cell::number(hours(seconds), seconds, Role::Text),
                None => Cell::missing("—"),
            },
            Cell::words(&its.account, Role::Dim),
            Cell::words(one.source.word(), Role::Dim),
        ],
        also: vec![("id", one.id.clone())],
    }
}

pub(in crate::pages) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    wanted.strip_prefix(CREDIT)?;
    let (all, _) = cx.desk.looks.credits.said.as_ref()?;
    let mut each = all
        .accounts
        .iter()
        .flat_map(|its| its.credits.iter().map(move |one| (its, one)));
    let (its, one) = each.find(|(its, one)| id(its, one) == wanted)?;
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let mut items = vec![
        fact("Left", &left(one)),
        fact("State", one.state.word()),
        fact("Expires", &one.expires_text),
        fact("Account", &format!("{} at {}", its.account, its.provider)),
        fact("Comes from", one.source.word()),
        fact("ID", &one.id),
    ];
    items.extend(one.first.iter().map(|its| fact("At first", its.text())));
    items.extend(
        one.per_hour
            .iter()
            .map(|its| fact("Per hour now", its.text())),
    );
    items.extend(one.lasts_seconds.map(|its| fact("Lasts", &hours(its))));
    items.extend(
        one.expiring
            .iter()
            .map(|its| fact("Expires first", its.text())),
    );
    if !one.only_for.is_empty() {
        items.push(fact("Only for", &one.only_for.join(", ")));
    }
    Some(Details {
        title: clean(&one.name),
        blocks: vec![Block::Boxed(Boxed::new("Credit", items))],
    })
}
