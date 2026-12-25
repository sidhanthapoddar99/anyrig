//! The person's own servers: how each one is, as it last said. Nothing here starts, ends or confirms one.

use anyrig_inventory::{standing::OwnState, view::OwnServerView};
use anyrig_types::words::{self, clean};
use jiff::{SignedDuration, Timestamp};

use super::{Cx, Details, View, asked, config_warning, lines_for_the_file, refused, usage};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const OWN: &str = "own:";
const NOT_KNOWN: &str = "not known";

const fn own_role(state: OwnState) -> Role {
    match state {
        OwnState::Reachable => Role::Good,
        OwnState::NotReachable => Role::Warn,
        OwnState::AnotherHostKey | OwnState::LoginRefused => Role::Bad,
        OwnState::NotAsked | OwnState::NotConfirmed | OwnState::NotInTheFile => Role::Dim,
    }
}

pub(super) fn list(cx: &Cx<'_>) -> View {
    let what = "Your own servers are in that file, so they are not known.";
    if let Some(warning) = config_warning(cx, what) {
        return View::of(vec![warning]);
    }
    let columns = vec![
        Column::new("Name", 10, 24, 0),
        Column::new("State", 14, 24, 0),
        Column::new("Address", 12, 32, 1),
        Column::new("Has", 10, 40, 3),
        Column::new("Runs", 5, 5, 2).right(),
        Column::new("Per hour", 10, 16, 4).right(),
        Column::new("Checked", 9, 14, 2).right(),
    ];
    let entries = cx.snapshot.own_servers.iter().map(|server| Entry {
        id: row_of(&server.name),
        cells: vec![
            Cell::words(&server.name, Role::Accent),
            Cell::words(&server.state.text(), own_role(server.state)),
            server.ssh.as_deref().map_or_else(
                || Cell::missing(NOT_KNOWN),
                |ssh| Cell::words(ssh, Role::Text),
            ),
            server.has.as_deref().map_or_else(
                || Cell::missing(NOT_KNOWN),
                |has| Cell::words(has, Role::Dim),
            ),
            Cell::number(
                server.open_runs.to_string(),
                server.open_runs as i128,
                Role::Text,
            ),
            match server.price_per_hour {
                Some(price) => Cell::number(words::price(price), price.micros(), Role::Text),
                None => Cell::missing("free"),
            },
            server.checked_at.map_or_else(
                || Cell::missing("never"),
                |at| {
                    let ago = cx.snapshot.read_at.duration_since(at);
                    Cell::number(
                        format!("{} ago", words::span(ago)),
                        i128::from(ago.as_secs()),
                        Role::Dim,
                    )
                },
            ),
        ],
        also: Vec::new(),
    });
    let table = Table::new(
        "Own servers",
        columns,
        "No server of your own is in the file yet.",
    )
    .entries(entries.collect());
    let lines = [
        "[servers.homelab]                # a name of your own",
        "ssh = \"sid@192.168.1.20\"        # user@host, and never a name from ~/.ssh/config",
        "key = \"~/.ssh/id_ed25519\"       # only ssh reads it. May be left out for your ssh agent",
        "description = \"Workstation in the office\"",
        "usd_per_hour = \"0.12\"            # may be left out",
    ];
    let says = "Or run anyrig server add. After you write it by hand, confirm its host key once with \
                anyrig server confirm. anyrig never starts or ends one of your own servers, and never \
                reads or changes ~/.ssh/config.";
    let write = lines_for_the_file("Add a server", says, &lines, cx);
    let mut after: Vec<_> = answers(cx).into_iter().collect();
    after.push(write);
    View::table(table, cx, after)
}

/// When they were asked, and what each one needs from a person. A screen confirms no host key, because somebody
/// has to compare it, so it names the command.
fn answers(cx: &Cx<'_>) -> Option<Block> {
    if cx.snapshot.own_servers.is_empty() {
        return None;
    }
    let look = &cx.desk.looks.own_servers;
    let mut items = asked(look, "Asking each of your servers how it is.", cx);
    let troubles = look.said.iter().flat_map(|(all, _)| all);
    for one in troubles {
        items.extend([Item::Gap, Item::Words(clean(&one.name), Role::Accent)]);
        items.extend(refused(&one.why));
    }
    for server in &cx.snapshot.own_servers {
        // The answer above names the way on for the others.
        let is_silent = matches!(
            server.state,
            OwnState::NotConfirmed | OwnState::NotInTheFile
        );
        if let Some(next) = server.next.as_ref().filter(|_| is_silent) {
            let what = server.state.word();
            items.push(Item::Words(
                format!("{} {what}: {}", clean(&server.name), clean(next)),
                Role::Text,
            ));
        }
    }
    Some(Block::Boxed(Boxed::new("Do they answer?", items)))
}

/// The row of the own server with this name. It opens the same page from every list.
pub(super) fn row_of(name: &str) -> String {
    format!("{OWN}{name}")
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let name = id.strip_prefix(OWN)?;
    let mut servers = cx.snapshot.own_servers.iter();
    Some(own_server(servers.find(|it| it.name == name)?, cx))
}

fn own_server(server: &OwnServerView, cx: &Cx<'_>) -> Details {
    let price = server
        .price_per_hour
        .map_or_else(|| "free".to_owned(), words::price);
    let description = if server.description.is_empty() {
        ("none".to_owned(), Role::Dim)
    } else {
        (clean(&server.description), Role::Text)
    };
    let known = |text: Option<String>| text.unwrap_or_else(|| NOT_KNOWN.to_owned());
    let or_not = |text: &Option<String>| known(text.as_deref().map(clean));
    let mib =
        |mib: Option<u64>| known(mib.map(|mib| words::bytes(mib.saturating_mul(1024 * 1024))));
    let ago = |at: Timestamp| {
        format!(
            "{} ago",
            words::span(cx.snapshot.read_at.duration_since(at))
        )
    };
    let hours = server.seconds_used.map(|seconds| {
        words::span(SignedDuration::from_secs(
            i64::try_from(seconds).unwrap_or(i64::MAX),
        ))
    });
    let mut items = vec![
        Item::Fact("State", server.state.text(), own_role(server.state)),
        Item::Fact("Address", or_not(&server.ssh), Role::Text),
        Item::Fact("Host key", or_not(&server.host_key_fingerprint), Role::Text),
        Item::Fact(
            "Asked",
            server.asked_at.map_or_else(|| "never".to_owned(), ago),
            Role::Text,
        ),
        Item::Fact(
            "Answered",
            server.checked_at.map_or_else(|| "never".to_owned(), ago),
            Role::Text,
        ),
        Item::Fact("System", or_not(&server.system), Role::Text),
        Item::Fact("Has", or_not(&server.has), Role::Text),
        Item::Fact("Free memory", mib(server.free_memory_mib), Role::Text),
        Item::Fact("Free disk", mib(server.free_disk_mib), Role::Text),
        Item::Fact(
            "Load",
            known(
                server
                    .load_percent
                    .map(|load| format!("{}.{:02}", load / 100, load % 100)),
            ),
            Role::Text,
        ),
        Item::Fact("Folder there", or_not(&server.folder), Role::Text),
        Item::Fact("Open commands", server.open_runs.to_string(), Role::Text),
        Item::Fact("Price", price, Role::Text),
        Item::Fact("Used", known(hours), Role::Text),
        Item::Fact(
            "Cost of that",
            known(server.cost.map(words::cost)),
            Role::Text,
        ),
        Item::Fact("Description", description.0, description.1),
        Item::Fact("Written in", clean(&cx.snapshot.settings.file), Role::Dim),
    ];
    if let Some(next) = &server.next {
        items.push(Item::Fact("Next", clean(next), Role::Accent));
    }
    let mut blocks = vec![Block::Boxed(Boxed::new("Own server", items))];
    if let Some(id) = &server.id {
        blocks.extend(usage::of_server(id.as_str(), cx));
    }
    Details {
        title: clean(&server.name),
        blocks,
    }
}
