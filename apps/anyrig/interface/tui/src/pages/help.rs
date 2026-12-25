//! How it works: the keys from the one table of keys, the signs, the commands and the files.

use anyrig_inventory::{standing::Standing, view::Snapshot};
use anyrig_types::words::clean;

use super::server::role;
use crate::{
    app::keys,
    theme::Role,
    widgets::{Block, Boxed, Item},
};

pub(super) fn blocks(snapshot: Option<&Snapshot>) -> Vec<Block> {
    let line = |name: &str, role, words| Item::Meaning(name.to_owned(), role, words);
    let mut blocks = Vec::new();
    for (place, keys) in keys::help() {
        let items = keys
            .into_iter()
            .map(|(name, does)| line(name, Role::Accent, does));
        blocks.push(Block::Boxed(Boxed::new(place, items.collect())));
    }
    let mut signs: Vec<_> = Standing::ALL
        .into_iter()
        .map(|standing| line(standing.word(), role(standing), standing.means()))
        .collect();
    signs.push(Item::Gap);
    signs.push(line("◇", Role::Dim, "planned, and not built yet"));
    signs.push(line(
        "★",
        Role::Accent,
        "the account that pays when nobody names one",
    ));
    signs.push(line("↑", Role::Info, "a newer version is out"));
    signs.push(line("▲", Role::Bad, "something needs you"));
    blocks.push(Block::Boxed(Boxed::new("Signs", signs)));
    let commands = [
        ("anyrig", "open this screen"),
        ("anyrig tui spending", "open it on a page"),
        (
            "anyrig status",
            "can each account start a server, and what is missing",
        ),
        ("anyrig types", "the machines you can rent, cheapest first"),
        (
            "anyrig quotas",
            "how much each provider lets you rent at once",
        ),
        ("anyrig reserved", "what you have paid for already"),
        ("anyrig up", "start a server that ends by itself"),
        ("anyrig ps", "the open servers"),
        (
            "anyrig ps --all",
            "what costs money on the accounts, whoever started it",
        ),
        ("anyrig extend", "let a server run longer"),
        ("anyrig down", "end a server now"),
        ("anyrig history", "what ran before"),
        (
            "anyrig config show",
            "every setting, and where it comes from",
        ),
        ("anyrig web", "the same pages in a browser"),
        (
            "anyrig service",
            "does the background service run, and what does it do",
        ),
        (
            "anyrig cost",
            "what was spent, what the providers bill, and what bills without a server",
        ),
        (
            "anyrig cli",
            "the provider's own command line, with your account and region",
        ),
        ("anyrig update", "get the newest version"),
        ("anyrig --help", "every command"),
    ];
    let commands = commands.map(|(name, does)| line(name, Role::Accent, does));
    blocks.push(Block::Boxed(Boxed::new("Commands", commands.into())));
    if let Some(snapshot) = snapshot {
        let fact = |label, words: &str| Item::Fact(label, clean(words), Role::Text);
        let files = vec![
            fact("Settings", &snapshot.settings.file),
            fact("Everything else", &snapshot.computer.home),
        ];
        blocks.push(Block::Boxed(Boxed::new("Files", files)));
    }
    blocks
}
