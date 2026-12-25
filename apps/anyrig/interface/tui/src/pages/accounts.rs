//! The accounts and the own servers that the config file names.

use anyrig_actions::accounts::{Checked, State};
use anyrig_inventory::view::{AccountView, OwnServerView, ProviderView};
use anyrig_types::words::{self, clean};

use super::{Cx, Details, View, asked, config_warning, lines_for_the_file, refused, spending};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Cell, Column, Entry, Item, Table},
};

const ACCOUNT: &str = "account:";
const OWN: &str = "own:";

pub(super) fn cloud(cx: &Cx<'_>) -> View {
    let what = "Your accounts are in that file, so they are not known.";
    if let Some(warning) = config_warning(cx, what) {
        return View::of(vec![warning, providers(cx)]);
    }
    let columns = vec![
        Column::new("Name", 10, 24, 0),
        Column::new("Provider", 8, 16, 0),
        Column::new("Profile", 8, 24, 3),
        Column::new("Region", 8, 18, 2),
        Column::new("State", 12, 14, 0),
        Column::new("Open", 5, 5, 4).right(),
        Column::new("This month", 12, 24, 0).right(),
    ];
    let entries = cx.snapshot.accounts.iter().map(|account| {
        let sign = if account.default { " ★" } else { "" };
        Entry {
            id: format!("{ACCOUNT}{}", account.name),
            cells: vec![
                Cell::words(&format!("{}{sign}", account.name), Role::Accent),
                Cell::words(&account.provider, Role::Text),
                Cell::words(&account.profile, Role::Dim),
                region(account),
                state(account, cx),
                Cell::number(
                    account.open_servers.to_string(),
                    account.open_servers as i128,
                    Role::Text,
                ),
                Cell::number(
                    words::cost(account.month),
                    account.month.micros(),
                    Role::Text,
                ),
            ],
            also: Vec::new(),
        }
    });
    let table = Table::new("Cloud accounts", columns, "No account is in the file yet.")
        .entries(entries.collect());
    let lines = [
        "[accounts.work]          # a name of your own",
        "provider = \"aws\"         # one of the providers above",
        "profile = \"work\"         # the login in the provider's own config",
        "region = \"us-east-1\"",
        "day = 20                 # dollars, may be left out",
    ];
    let says = "An account is written by hand. Never put a key or a password there: anyrig refuses \
                the file then.";
    let write = lines_for_the_file("Add an account", says, &lines, cx);
    let mut after: Vec<_> = checked(cx)
        .into_iter()
        .chain(super::allowed::calls(cx))
        .collect();
    after.extend([providers(cx), write]);
    View::table(table, cx, after)
}

/// What the provider said about an account when it was asked last.
fn said<'a>(name: &str, cx: &Cx<'a>) -> Option<&'a Checked> {
    let (all, _) = cx.desk.looks.accounts.said.as_ref()?;
    all.iter().find(|one| one.account == name)
}

const fn role(state: State) -> Role {
    match state {
        State::Ready => Role::Good,
        State::NotReady => Role::Bad,
        State::CannotTell => Role::Warn,
        State::NotBuilt | State::NotAsked => Role::Dim,
    }
}

fn state(account: &AccountView, cx: &Cx<'_>) -> Cell {
    match said(&account.name, cx) {
        Some(one) => Cell::words(&one.says, role(one.state)),
        None if cx.desk.looks.accounts.waits() => Cell::missing("asking…"),
        None => Cell::missing(State::NotAsked.word()),
    }
}

/// What is missing before each account can start a server, with the way to fix it.
fn checked(cx: &Cx<'_>) -> Option<Block> {
    if cx.snapshot.accounts.is_empty() {
        return None;
    }
    let look = &cx.desk.looks.accounts;
    let mut items = asked(look, "Asking each provider about your login.", cx);
    let all = look.said.iter().flat_map(|(all, _)| all);
    let (whole, lacking): (Vec<_>, Vec<_>) = all.partition(|one| one.missing.is_empty());
    let title = |one: &Checked| {
        let title = format!("{}: {}", clean(&one.account), one.says);
        Item::Words(title, role(one.state))
    };
    items.extend(whole.into_iter().map(title));
    for one in lacking {
        items.extend([Item::Gap, title(one)]);
        items.extend(one.missing.iter().flat_map(refused));
    }
    Some(Block::Boxed(Boxed::new("Can they start a server?", items)))
}

fn region(account: &AccountView) -> Cell {
    account.region.as_deref().map_or_else(
        || Cell::missing("not set"),
        |region| Cell::words(region, Role::Dim),
    )
}

fn providers(cx: &Cx<'_>) -> Block {
    let all = &cx.snapshot.providers;
    let widest = |of: fn(&ProviderView) -> &String| {
        let widths = all.iter().map(|provider| crate::text::width(of(provider)));
        widths.max().unwrap_or(0) + 2
    };
    let (names, titles) = (widest(|it| &it.name), widest(|it| &it.title));
    let providers = all.iter().map(|provider| {
        let (word, role) = match (provider.built, provider.tried) {
            (true, true) => ("● works in this version", Role::Good),
            (true, false) => ("● built, never tried for real", Role::Warn),
            (false, _) => ("◇ not built yet", Role::Dim),
        };
        let cell = |words: &str, room: usize| format!("{:<room$}", clean(words));
        Item::Line(ratatui::text::Line::from(vec![
            ratatui::text::Span::styled(cell(&provider.name, names), cx.theme.style(Role::Text)),
            ratatui::text::Span::styled(cell(&provider.title, titles), cx.theme.style(Role::Dim)),
            ratatui::text::Span::styled(word, cx.theme.style(role)),
        ]))
    });
    Block::Boxed(Boxed::new("Providers", providers.collect()))
}

pub(super) fn own_servers(cx: &Cx<'_>) -> View {
    let what = "Your own servers are in that file, so they are not known.";
    if let Some(warning) = config_warning(cx, what) {
        return View::of(vec![warning]);
    }
    let columns = vec![
        Column::new("Name", 10, 24, 0),
        Column::new("Ssh host", 8, 24, 0),
        Column::new("Per hour", 12, 24, 1).right(),
        Column::new("Description", 12, 70, 2),
    ];
    let entries = cx.snapshot.own_servers.iter().map(|server| Entry {
        id: format!("{OWN}{}", server.name),
        cells: vec![
            Cell::words(&server.name, Role::Accent),
            Cell::words(&server.ssh, Role::Text),
            match server.price_per_hour {
                Some(price) => Cell::number(words::price(price), price.micros(), Role::Text),
                None => Cell::missing("free"),
            },
            Cell::words(&server.description, Role::Dim),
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
        "[servers.homelab]        # a name of your own",
        "ssh = \"homelab\"          # the host in ~/.ssh/config",
        "description = \"Workstation in the office\"",
        "usd_per_hour = \"0.12\"    # may be left out",
    ];
    let says =
        "anyrig never starts or ends one of your own servers, and never changes ~/.ssh/config.";
    let write = lines_for_the_file("Add a server", says, &lines, cx);
    View::table(table, cx, vec![write])
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    if let Some(name) = id.strip_prefix(ACCOUNT) {
        let mut accounts = cx.snapshot.accounts.iter();
        return Some(account(accounts.find(|it| it.name == name)?, cx));
    }
    let name = id.strip_prefix(OWN)?;
    let mut servers = cx.snapshot.own_servers.iter();
    Some(own_server(servers.find(|it| it.name == name)?, cx))
}

fn account(account: &AccountView, cx: &Cx<'_>) -> Details {
    let limits = cx.snapshot.limits.iter();
    let its: Vec<_> = limits
        .filter(|limit| limit.account.as_ref() == Some(&account.name))
        .collect();
    let pays = if account.default {
        "yes ★, when nobody names one"
    } else {
        "only when it is named"
    };
    let region = account.region.as_deref().unwrap_or("not set");
    let least = its.iter().any(|limit| limit.at_least);
    let items = vec![
        Item::Fact("Provider", clean(&account.provider), Role::Text),
        Item::Fact("Profile", clean(&account.profile), Role::Text),
        Item::Fact("Region", clean(region), Role::Text),
        Item::Fact("Pays", pays.to_owned(), Role::Text),
        Item::Fact("Open servers", account.open_servers.to_string(), Role::Text),
        Item::Fact("Today", super::sum(account.today, least), Role::Text),
        Item::Fact("This month", super::sum(account.month, least), Role::Text),
    ];
    let mut blocks = vec![Block::Boxed(Boxed::new("Account", items))];
    blocks.extend(said(&account.name, cx).map(login));
    blocks.push(spending::whose(&its, cx.theme));
    Details {
        title: clean(&account.name),
        blocks,
    }
}

/// What its provider said about the login.
fn login(one: &Checked) -> Block {
    let or_not = |text: &Option<String>| {
        let text = text.as_deref();
        text.map_or_else(|| "not known".to_owned(), clean)
    };
    let may_start = match one.may_start {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not known",
    };
    let mut items = vec![
        Item::Fact("State", one.says.clone(), role(one.state)),
        Item::Fact("Account ID", or_not(&one.account_id), Role::Text),
        Item::Fact("May start", may_start.to_owned(), Role::Text),
        Item::Fact("Asked about", or_not(&one.asked_about), Role::Text),
    ];
    items.extend(one.missing.iter().flat_map(refused));
    Block::Boxed(Boxed::new("Login", items))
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
    let items = vec![
        Item::Fact("Ssh host", clean(&server.ssh), Role::Text),
        Item::Fact("Price", price, Role::Text),
        Item::Fact("Description", description.0, description.1),
        Item::Fact("Written in", clean(&cx.snapshot.settings.file), Role::Dim),
    ];
    Details {
        title: clean(&server.name),
        blocks: vec![Block::Boxed(Boxed::new("Own server", items))],
    }
}
