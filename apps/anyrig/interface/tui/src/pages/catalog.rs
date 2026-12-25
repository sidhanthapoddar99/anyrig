//! The types of server that the accounts can have, with what each has and costs.

use anyrig_actions::{
    form::paid,
    need::{Need, SHORT},
    types::{Listing, Offered},
};
use anyrig_types::{
    server::Capacity,
    words::{clean, count},
};

use super::{Cx, Details, View, asked};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const TYPE: &str = "type:";

fn id(one: &Offered) -> String {
    let paid = paid(one.capacity);
    format!(
        "{TYPE}{}/{}/{paid}/{}",
        one.account, one.region, one.server_type
    )
}

pub(super) fn types(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.types;
    let mut items = vec![Item::Words(
        format!("Find by a name, or by what you need: press / and write {SHORT}"),
        Role::Dim,
    )];
    items.extend(asked(look, "Asking your accounts what they can rent.", cx));
    let Some((listing, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    items.extend(accounts(listing));
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table(listing, cx)),
        ],
        beside: true,
    }
}

/// How old each list is, and which account has none.
fn accounts(listing: &Listing) -> impl Iterator<Item = Item> {
    listing.asked.iter().flat_map(|one| {
        let account = clean(&one.account);
        if let Some(why) = &one.problem {
            let words = format!("▲ {account} has no list. {}. {}", why.message, why.fix);
            return vec![Item::Words(words, Role::Bad)];
        }
        let region = one.region.as_deref().unwrap_or("no region");
        let age = one.age.as_deref().unwrap_or("not known");
        let words = format!(
            "{account}: {} in {}, the list is {age} old",
            count(one.types, "type"),
            clean(region)
        );
        let mut items = vec![Item::Words(words, Role::Dim)];
        items.extend(super::old(&one.account, one.old.as_deref()));
        items
    })
}

fn table(listing: &Listing, cx: &Cx<'_>) -> Table {
    let columns = vec![
        Column::new("Type", 12, 24, 0),
        Column::new("CPUs", 9, 10, 0).right(),
        Column::new("Memory", 9, 12, 0).right(),
        Column::new("GPU", 10, 30, 2),
        Column::new("Built as", 7, 10, 5),
        Column::new("Price", 10, 20, 0).right(),
        Column::new("Account", 7, 18, 4),
        Column::new("Region", 8, 16, 6),
    ];
    let all = &listing.types;
    let (some, empty): (Vec<_>, _) = match Need::typed(cx.find) {
        None => (all.iter().collect(), "No account has a type.".to_owned()),
        Some(Ok(need)) => {
            let fits = |one: &&Offered| need.fits(&one.specs, one.price_per_hour);
            let empty = format!("No type is certain to have {}.", need.text());
            (all.iter().filter(fits).collect(), empty)
        }
        Some(Err(why)) => (Vec::new(), format!("This is no need yet: {why}.")),
    };
    let is_need = Need::typed(cx.find).is_some();
    let entries = some.into_iter().map(entry).collect();
    let table = Table::new("Machine types", columns, &empty).entries(entries);
    if is_need {
        table.picked(cx.find, all.len(), cx.sort)
    } else {
        table.arranged(cx.find, cx.sort)
    }
}

fn entry(one: &Offered) -> Entry {
    let gpus = one.specs.gpus.as_ref();
    Entry {
        id: id(one),
        cells: vec![
            Cell::words(&one.server_type, Role::Accent),
            amount(&one.has.cpus, one.specs.cpus.map(i128::from)),
            amount(&one.has.memory, one.specs.memory_mib.map(i128::from)),
            amount(&one.has.gpus, gpus.map(|gpus| i128::from(gpus.count))),
            match one.specs.arch {
                Some(_) => Cell::words(&one.has.arch, Role::Dim),
                None => Cell::missing(&one.has.arch),
            },
            Cell::number(price(one), one.price_per_hour.micros(), Role::Text),
            Cell::words(&one.account, Role::Dim),
            Cell::words(&one.region, Role::Dim),
        ],
        also: vec![("provider", one.provider.clone())],
    }
}

/// The provider can take a spot server back, so its price never stands there without that word.
fn price(one: &Offered) -> String {
    match one.capacity {
        Capacity::OnDemand => one.price.clone(),
        Capacity::Spot => format!("{} spot", one.price),
    }
}

/// An amount that is sorted by its number. One that nobody knows says so.
fn amount(words: &str, number: Option<i128>) -> Cell {
    match number {
        Some(number) => Cell::number(clean(words), number, Role::Text),
        None => Cell::missing(&clean(words)),
    }
}

pub(super) fn details(wanted: &str, cx: &Cx<'_>) -> Option<Details> {
    wanted.strip_prefix(TYPE)?;
    let (listing, _) = cx.desk.looks.types.said.as_ref()?;
    let one = listing.types.iter().find(|one| id(one) == wanted)?;
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let items = vec![
        fact("CPUs", &one.has.cpus),
        fact("Memory", &one.has.memory),
        fact("GPU", &one.has.gpus),
        fact("Built as", &one.has.arch),
        fact("Price", &one.price),
        fact("Paid", paid(one.capacity)),
        fact("Account", &format!("{} at {}", one.account, one.provider)),
        fact("Region", &one.region),
    ];
    let how = format!(
        "anyrig up --type {} --account {} --region {} --for 2h",
        one.server_type, one.account, one.region
    );
    let start = vec![
        Item::Words(clean(&how), Role::Text),
        Item::Words(
            "Or choose it under Servers, Start a server.".to_owned(),
            Role::Dim,
        ),
    ];
    Some(Details {
        title: clean(&one.server_type),
        blocks: vec![
            Block::Boxed(Boxed::new("Machine type", items)),
            Block::Boxed(Boxed::new("Start one", start)),
        ],
    })
}
