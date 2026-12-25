//! What each account may have at once, and what it has paid for already. Both pages only look.

use anyrig_actions::{
    form::paid,
    quota::{AskedLimits, Limit},
    reserved::{Asked, Reserved},
};
use anyrig_types::{cause::Refusal, words::clean};

use super::{Cx, Details, View, asked};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const QUOTA: &str = "quota:";
const RESERVED: &str = "reserved:";

fn quota_id(one: &Limit) -> String {
    let how = one.capacity.map(paid).unwrap_or("all");
    format!("{QUOTA}{}/{}/{how}/{}", one.account, one.region, one.name)
}

fn reserved_id(one: &Reserved) -> String {
    format!("{RESERVED}{}/{}", one.account, one.id)
}

/// Why an account is missing in the list, because a list without it would look as if it had nothing.
fn missing(account: &str, problem: Option<&Refusal>, old: Option<&String>) -> Option<Item> {
    let account = clean(account);
    if let Some(why) = problem {
        let words = format!("▲ {account} is not known. {}. {}", why.message, why.fix);
        return Some(Item::Words(words, Role::Bad));
    }
    old.map(|old| Item::Words(format!("{account}: {}", clean(old)), Role::Warn))
}

pub(super) fn quotas(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.quotas;
    let mut items = vec![Item::Words(
        "What each provider lets an account have at once, in the account's own region. anyrig never asks a provider \
         for more by itself."
            .to_owned(),
        Role::Dim,
    )];
    items.extend(asked(look, "Asking your accounts for their quotas.", cx));
    let Some((said, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    let of = |one: &AskedLimits| missing(&one.account, one.problem.as_ref(), one.old.as_ref());
    items.extend(said.asked.iter().filter_map(of));
    let columns = vec![
        Column::new("Account", 7, 18, 0),
        Column::new("Region", 8, 16, 4),
        Column::new("What", 16, 44, 0),
        Column::new("In use", 9, 16, 0).right(),
        Column::new("Allowed", 9, 16, 0).right(),
        Column::new("Used", 6, 9, 3).right(),
    ];
    let none = if said.asked.is_empty() {
        "No account is set up, so nobody was asked."
    } else {
        "No provider named a quota."
    };
    let entries = said.quotas.iter().map(quota).collect();
    let table = Table::new("Quotas", columns, none).entries(entries);
    page(items, table, cx)
}

fn page(items: Vec<Item>, table: Table, cx: &Cx<'_>) -> View {
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
        ],
        beside: true,
    }
}

/// How close each login is to the calls that its provider allows. anyrig counts them itself, so this asks nobody.
pub(super) fn calls(cx: &Cx<'_>) -> Option<Block> {
    let (all, _) = cx.desk.looks.accounts.said.as_ref()?;
    let mut items = Vec::new();
    for one in all.iter().filter(|one| !one.calls.is_empty()) {
        items.push(Item::Words(clean(&one.account), Role::Text));
        items.extend(one.calls.iter().map(|call| {
            let (sign, role) = match call.holds_until {
                Some(_) => ("▲ ", Role::Warn),
                None => ("", Role::Dim),
            };
            Item::Words(format!("{sign}{}", clean(&call.in_words())), role)
        }));
    }
    (!items.is_empty()).then(|| Block::Boxed(Boxed::new("Calls to the providers", items)))
}

const fn role(one: &Limit) -> Role {
    if one.is_close { Role::Warn } else { Role::Text }
}

fn quota(one: &Limit) -> Entry {
    Entry {
        id: quota_id(one),
        cells: vec![
            Cell::words(&one.account, Role::Dim),
            Cell::words(&one.region, Role::Dim),
            Cell::words(&one.name, Role::Accent),
            match one.used {
                Some(used) => Cell::number(clean(&one.used_says), i128::from(used), role(one)),
                None => Cell::missing(&one.used_says),
            },
            Cell::number(clean(&one.allowed_says), i128::from(one.most), Role::Text),
            match one.percent {
                Some(percent) => Cell::number(share(one, percent), i128::from(percent), role(one)),
                None => Cell::missing("not known"),
            },
        ],
        also: vec![("provider", one.provider.clone())],
    }
}

/// Colour never stands without a word.
fn share(one: &Limit, percent: u64) -> String {
    if one.is_close {
        format!("▲ {percent}%")
    } else {
        format!("{percent}%")
    }
}

pub(super) fn reserved(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.reserved;
    let mut items = vec![Item::Words(
        "What your accounts pay for already. anyrig only looks at it, and never buys, changes or ends any. The caps \
         count the full price of every server all the same."
            .to_owned(),
        Role::Dim,
    )];
    items.extend(asked(
        look,
        "Asking your accounts what they have reserved.",
        cx,
    ));
    let Some((said, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    let of = |one: &Asked| missing(&one.account, one.problem.as_ref(), one.old.as_ref());
    items.extend(said.asked.iter().filter_map(of));
    let columns = vec![
        Column::new("What", 12, 28, 0),
        Column::new("Type", 10, 20, 0),
        Column::new("Count", 5, 9, 2).right(),
        Column::new("Free", 5, 9, 0).right(),
        Column::new("Price", 10, 14, 3).right(),
        Column::new("Ends", 10, 34, 4),
        Column::new("Account", 7, 18, 0),
        Column::new("Region", 8, 16, 5),
    ];
    let none = if said.asked.iter().any(|one| one.problem.is_some()) {
        "Nothing was seen, and not every account could be asked."
    } else {
        "No account has reserved anything."
    };
    let entries = said.reserved.iter().map(entry).collect();
    let table = Table::new("Reserved", columns, none).entries(entries);
    page(items, table, cx)
}

fn entry(one: &Reserved) -> Entry {
    let number = |number: Option<u32>, role| match number {
        Some(number) => Cell::number(number.to_string(), i128::from(number), role),
        None => Cell::missing("not known"),
    };
    let free = if one.is_wasted {
        Role::Warn
    } else {
        Role::Text
    };
    Entry {
        id: reserved_id(one),
        cells: vec![
            Cell::words(&one.kind, Role::Accent),
            Cell::words(one.server_type.as_deref().unwrap_or("any"), Role::Text),
            number(one.count, Role::Text),
            number(one.free, free),
            match one.price_per_hour {
                Some(price) => Cell::number(one.price.clone(), price.micros(), Role::Text),
                None => Cell::missing(&one.price),
            },
            match one.ends {
                Some(end) => Cell::number(one.ends_says.clone(), end.as_second(), Role::Dim),
                None => Cell::missing(&one.ends_says),
            },
            Cell::words(&one.account, Role::Dim),
            Cell::words(one.region.as_deref().unwrap_or("any"), Role::Dim),
        ],
        also: vec![("ID", one.id.clone()), ("provider", one.provider.clone())],
    }
}

fn fact(name: &'static str, words: &str) -> Item {
    Item::Fact(name, clean(words), Role::Text)
}

pub(super) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    let looks = &cx.desk.looks;
    if wanted.starts_with(QUOTA) {
        let (said, _) = looks.quotas.said.as_ref()?;
        let one = said.quotas.iter().find(|one| quota_id(one) == wanted)?;
        return Some(about_quota(one));
    }
    wanted.strip_prefix(RESERVED)?;
    let (said, _) = looks.reserved.said.as_ref()?;
    let one = said
        .reserved
        .iter()
        .find(|one| reserved_id(one) == wanted)?;
    Some(about_reserved(one))
}

fn about_quota(one: &Limit) -> Details {
    let items = vec![
        fact("In use", &one.used_says),
        fact("Allowed", &one.allowed_says),
        fact("Counts", one.capacity.map_or("every way to pay", paid)),
        fact("Account", &format!("{} at {}", one.account, one.provider)),
        fact("Region", &one.region),
    ];
    let more = match &one.more {
        Some(page) => clean(page),
        None => "The provider names no page for it. Look into its own console.".to_owned(),
    };
    Details {
        title: clean(&one.name),
        blocks: vec![
            Block::Boxed(Boxed::new("Quota", items)),
            Block::Boxed(Boxed::new(
                "Ask the provider for more",
                vec![Item::Words(more, Role::Text)],
            )),
        ],
    }
}

fn about_reserved(one: &Reserved) -> Details {
    let number = |number: Option<u32>| {
        number.map_or_else(|| "not known".to_owned(), |number| number.to_string())
    };
    let mut items = vec![
        fact("What", &one.kind),
        fact("Type", one.server_type.as_deref().unwrap_or("any")),
        fact("Count", &number(one.count)),
        fact("Free", &number(one.free)),
        fact("Price", &one.price),
        fact("Ends", &one.ends_says),
        fact("Account", &format!("{} at {}", one.account, one.provider)),
        fact("Region", one.region.as_deref().unwrap_or("any")),
        fact("Provider's ID", &one.id),
    ];
    if one.is_wasted {
        items.push(Item::Words(
            "▲ It bills also while nobody uses it, and there are free places now.".to_owned(),
            Role::Warn,
        ));
    }
    Details {
        title: clean(&one.kind),
        blocks: vec![Block::Boxed(Boxed::new("Paid already", items))],
    }
}
