//! Who this computer is.

use anyrig_types::words::clean;

use super::{Cx, View};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item},
};

pub(super) fn this_computer(cx: &Cx<'_>) -> View {
    let computer = &cx.snapshot.computer;
    let fact = |label, words: &str| Item::Fact(label, clean(words), Role::Text);
    let who = vec![
        fact("Name", &computer.name),
        fact("Node ID", computer.id.as_str()),
        fact(
            "System",
            &format!("{}, {}", computer.system, computer.processor),
        ),
        Item::Gap,
        Item::Words(
            "Other computers will know this one by its node ID. It is made from a key that never leaves \
             this computer, so it stays the same when the name or the address changes."
                .to_owned(),
            Role::Dim,
        ),
    ];
    let newer = computer.newer.as_ref().map_or_else(
        || ("no newer one is known".to_owned(), Role::Dim),
        |newer| {
            let words = format!("↑ {} is out. Get it with: anyrig update", clean(newer));
            (words, Role::Info)
        },
    );
    let program = vec![
        fact("Version", &computer.version),
        Item::Fact("Newer", newer.0, newer.1),
        fact("Home", &computer.home),
        fact("Settings", &cx.snapshot.settings.file),
    ];
    let alone = vec![
        Item::Words("○ connected to no other computer".to_owned(), Role::Dim),
        Item::Words(
            "The pages beside this one show how computers will share their power, and what you will be \
             able to allow."
                .to_owned(),
            Role::Dim,
        ),
    ];
    View::of(vec![
        Block::Boxed(Boxed::new("This computer", who)),
        Block::Boxed(Boxed::new("anyrig", program)),
        Block::Boxed(Boxed::new("The network", alone)),
    ])
}
