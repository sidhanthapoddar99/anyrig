//! One server: where it stands, in a word and a sentence, and everything that is known of it.

use anyrig_inventory::{standing::Standing, view::ServerView};
use anyrig_types::{
    server::{Capacity, EndedHow},
    words::{self, clean},
};

use super::{Cx, Details, runs, sum};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item},
};

pub(super) const fn role(standing: Standing) -> Role {
    match standing {
        Standing::PastItsEnd => Role::Bad,
        Standing::Asked | Standing::Starting | Standing::Ending => Role::Warn,
        Standing::Running => Role::Good,
        Standing::Gone => Role::Dim,
    }
}

/// The most urgent first.
pub(super) const fn order(standing: Standing) -> i128 {
    5 - standing as i128
}

pub(super) const fn capacity(capacity: Capacity) -> &'static str {
    match capacity {
        Capacity::OnDemand => "on demand",
        Capacity::Spot => "Spot, the provider may take it back",
    }
}

pub(super) fn account(server: &ServerView) -> String {
    clean(server.account_or_profile())
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let mut servers = cx.snapshot.servers.iter();
    let server = servers.find(|server| server.id.as_str() == id)?;
    let blocks = vec![
        state(server, cx),
        money(server, cx),
        machine(server),
        Block::Table(runs::commands_of(id, cx)),
        Block::Table(runs::copies_of(id, cx)),
    ];
    Some(Details {
        title: clean(&server.name),
        blocks,
    })
}

fn state(server: &ServerView, cx: &Cx<'_>) -> Block {
    let standing = Standing::of(server, cx.now);
    let mut items = vec![
        Item::Words(standing.word().to_owned(), role(standing)),
        Item::Words(standing.means().to_owned(), Role::Text),
    ];
    let about =
        |problem: &&anyrig_inventory::view::Problem| problem.server == Some(server.id.clone());
    for problem in cx.snapshot.problems.iter().filter(about) {
        items.push(Item::Gap);
        items.extend(super::refused(&problem.refusal));
    }
    items.push(Item::Gap);
    let whole = |at| cx.times.whole(at);
    match server.started_at {
        Some(at) => items.push(Item::Fact("Started", whole(at), Role::Text)),
        None => {
            items.push(Item::Fact(
                "Asked for",
                whole(server.created_at),
                Role::Text,
            ));
            items.push(Item::Fact("Started", "not known".to_owned(), Role::Dim));
        }
    }
    if let Some(gone) = server.gone_at {
        items.push(Item::Fact("Gone", whole(gone), Role::Text));
        let ran = words::span(gone.duration_since(server.begin()));
        items.push(Item::Fact("Ran for", ran, Role::Text));
        items.extend(server.taking.ended_how.map(|how| {
            let (words, role) = match how {
                EndedHow::ByItself => ("by itself", Role::Text),
                EndedHow::ByYou => ("by you", Role::Text),
                EndedHow::TakenBack => ("its provider took it back", Role::Warn),
                EndedHow::NotKnown => ("not known", Role::Dim),
            };
            Item::Fact("Ended", words.to_owned(), role)
        }));
    } else {
        items.extend(its_end(server, cx));
        items.extend(server.taking.notice.map(|at| {
            let words = format!("{}. What runs on it ends with it", whole(at));
            Item::Fact("Taken back", words, Role::Bad)
        }));
    }
    Block::Boxed(Boxed::new("State", items))
}

/// When it ends. Without a proof there is only a plan, and nothing counts down to a plan.
fn its_end(server: &ServerView, cx: &Cx<'_>) -> Vec<Item> {
    let Some(proved) = server.proved_end else {
        let planned = cx.times.when(server.reserved_end, cx.now);
        let is = if server.reserved_end > cx.now {
            "is"
        } else {
            "was"
        };
        let words = format!("not proved. The planned end {is} {planned}");
        return vec![Item::Fact("Ends by itself", words, Role::Warn)];
    };
    let left = proved.duration_since(cx.now);
    let (left, role) = if left.is_positive() {
        (words::span(left), Role::Text)
    } else {
        let ago = words::span(-left);
        (format!("none, it passed {ago} ago"), Role::Bad)
    };
    vec![
        Item::Fact("Ends by itself", cx.times.whole(proved), Role::Text),
        Item::Fact("Time left", left, role),
    ]
}

fn money(server: &ServerView, cx: &Cx<'_>) -> Block {
    let unknown = || ("not known".to_owned(), Role::Dim);
    let known = |amount| (sum(amount, false), Role::Text);
    let (mut cost, role) = server.cost_so_far.map_or_else(unknown, known);
    if server.taking.now_per_hour.is_some() && server.cost_so_far.is_some() {
        // Nobody tells anyrig when the price of a spot server moves.
        cost += ", at the price of its start";
    }
    let label = if server.open { "Cost so far" } else { "Cost" };
    let mut items = vec![Item::Fact(label, cost, role)];
    let standing = Standing::of(server, cx.now);
    if matches!(standing, Standing::PastItsEnd | Standing::Ending) {
        // It can cost more than was set aside for it.
        let words = "not known yet, because the provider has not confirmed that it stopped";
        items.push(Item::Fact("Final cost", words.to_owned(), Role::Warn));
    }
    let price = words::price(server.price_per_hour);
    let price = match server.taking.now_per_hour {
        Some(now) => format!("{}, and never more than {price}", words::price(now)),
        None => price,
    };
    items.push(Item::Fact("Price", price, Role::Text));
    if standing != Standing::Gone {
        let (aside, role) = server.still_reserved.map_or_else(unknown, known);
        let until = cx.times.whole(server.reserved_end);
        let aside = format!("{aside}, for the time until {until}");
        items.push(Item::Fact("Money set aside", aside, role));
    }
    items.push(Item::Fact(
        "Capacity",
        capacity(server.capacity).to_owned(),
        Role::Text,
    ));
    Block::Boxed(Boxed::new("Money", items))
}

fn machine(server: &ServerView) -> Block {
    let text = |label, words: &str| Item::Fact(label, clean(words), Role::Text);
    let maybe = |label, words: Option<&str>, none: &str| match words {
        Some(words) => text(label, words),
        None => Item::Fact(label, none.to_owned(), Role::Dim),
    };
    let mut items = vec![
        text("Type", &server.server_type),
        text("Provider", &server.provider),
        text("Region", &server.region),
        maybe(
            "Account",
            server.account.as_deref(),
            "no longer in the settings file",
        ),
        text("Profile", &server.profile),
        text("Account ID", &server.account_id),
        maybe(
            "Provider's ID",
            server.provider_id.as_deref(),
            "the provider has not said it",
        ),
        maybe("Project", server.project.as_deref(), "none"),
    ];
    if !server.description.is_empty() {
        items.push(text("Description", &server.description));
    }
    let labels: Vec<_> = server
        .labels
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    items.push(maybe(
        "Labels",
        (!labels.is_empty()).then(|| labels.join("  ")).as_deref(),
        "none",
    ));
    items.push(text(
        "Asked for by",
        if server.mine {
            "this computer"
        } else {
            server.requester.as_str()
        },
    ));
    items.push(text("Record", server.id.as_str()));
    Block::Boxed(Boxed::new("Machine", items))
}
