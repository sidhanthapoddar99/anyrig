//! Everything that costs money on the accounts, whoever started it. It is only for looking, so no row of it can
//! be ended here.

use anyrig_actions::everything::{Held, Holding, Whose};
use anyrig_types::words::{clean, span};

use super::{Cx, Details, View, asked, project_cell};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const THING: &str = "thing:";

fn id(its: &Holding, one: &Held) -> String {
    format!("{THING}{}/{}/{}", its.account, one.region, one.id)
}

pub(super) fn everything(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.everything;
    let mut items = vec![Item::Words(
        "This page only looks. anyrig ends what this computer started, under Running, and nothing else."
            .to_owned(),
        Role::Dim,
    )];
    items.extend(asked(look, "Asking your accounts what they hold.", cx));
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    for its in all {
        if let Some(why) = &its.problem {
            let what = clean(&its.not_seen());
            let words = format!("▲ {what} was not seen. {}. {}", why.message, why.fix);
            items.push(Item::Words(words, Role::Bad));
        }
        items.extend(super::old(&its.account, its.old.as_deref()));
        if !its.regions.is_empty() {
            let (account, regions) = (clean(&its.account), clean(&its.regions.join(", ")));
            let words = format!("{account}: looked in {regions}");
            items.push(Item::Words(words, Role::Dim));
        }
    }
    let columns = vec![
        Column::new("Name", 14, 30, 0),
        Column::new("Whose", 14, 24, 0),
        Column::new("Type", 12, 20, 2),
        Column::new("State", 8, 14, 0),
        Column::new("Age", 7, 9, 1).right(),
        Column::new("Project", 7, 18, 5),
        Column::new("Account", 7, 18, 4),
        Column::new("Region", 8, 16, 6),
    ];
    let entries = all
        .iter()
        .flat_map(|its| its.things.iter().map(move |one| entry(its, one, cx)));
    let none = if all.is_empty() {
        "No account is set up, so nobody was asked."
    } else {
        "Nothing that costs money was seen."
    };
    let table = Table::new("On the accounts", columns, none).entries(entries.collect());
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
        ],
        beside: true,
    }
}

const fn role(whose: Whose) -> Role {
    match whose {
        Whose::Ours => Role::Text,
        Whose::OtherAnyrig | Whose::SomebodyElse => Role::Dim,
        Whose::CopiedTag | Whose::CannotTell => Role::Warn,
    }
}

fn entry(its: &Holding, one: &Held, cx: &Cx<'_>) -> Entry {
    Entry {
        id: id(its, one),
        cells: vec![
            match &one.name {
                Some(name) => Cell::words(name, Role::Accent),
                None => Cell::words(&one.id, Role::Accent),
            },
            Cell::words(&one.whose_text, role(one.whose)),
            // A disk has no type, and it is the only thing here that is no server.
            Cell::words(
                one.server_type.as_deref().unwrap_or(one.kind.word()),
                Role::Text,
            ),
            Cell::words(&one.state, Role::Text),
            match one.started_at {
                Some(at) => {
                    let age = cx.now.duration_since(at);
                    Cell::number(span(age), age.as_secs(), Role::Text)
                }
                None => Cell::missing("not known"),
            },
            project_cell(one.project.as_deref()),
            Cell::words(&its.account, Role::Dim),
            Cell::words(&one.region, Role::Dim),
        ],
        also: vec![
            ("provider's ID", one.id.clone()),
            ("provider", its.provider.clone()),
        ],
    }
}

pub(super) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    wanted.strip_prefix(THING)?;
    let (all, _) = cx.desk.looks.everything.said.as_ref()?;
    let mut things = all
        .iter()
        .flat_map(|its| its.things.iter().map(move |one| (its, one)));
    let (its, one) = things.find(|(its, one)| id(its, one) == wanted)?;
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let or_none = |text: &Option<String>| text.clone().unwrap_or_else(|| "none".to_owned());
    let time = |at| cx.times.when(at, cx.now);
    let mut items = vec![
        fact("What", one.kind.word()),
        Item::Fact("Whose", clean(&one.whose_text), role(one.whose)),
        fact("State", &one.state),
        fact("Type", &or_none(&one.server_type)),
        fact("Project", &or_none(&one.project)),
        fact("Account", &format!("{} at {}", its.account, its.provider)),
        fact("Region", &one.region),
        fact("Provider's ID", &one.id),
    ];
    items.extend(one.started_at.map(|at| fact("Started", &time(at))));
    // An extension moves the real end and leaves this tag as it was.
    items.extend(
        one.planned_end
            .map(|at| fact("End at its start", &time(at))),
    );
    items.extend(one.server.iter().map(|id| fact("Record", id.as_str())));
    let says = vec![Item::Words(one.whose.means().to_owned(), Role::Text)];
    Some(Details {
        title: clean(one.name.as_ref().unwrap_or(&one.id)),
        blocks: vec![
            Block::Boxed(Boxed::new("On the account", items)),
            Block::Boxed(Boxed::new("Who can end it", says)),
        ],
    })
}
