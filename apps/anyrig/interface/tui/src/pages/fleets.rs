//! What this computer keeps going: fleets, pools and served models. Everything here comes from its own records.
//!
//! These pages only look. Each one names the command that starts or ends something, because an end needs a whole
//! name typed, and the command asks for it with everything that ends in sight.

use anyrig_fleets::{
    fleet::{FleetState, FleetView, MemberState},
    model::{ModelState, ModelView},
    pool::{PoolState, PoolView},
};
use anyrig_types::{
    cause::Refusal,
    money::Usd,
    words::{clean, cost, price, span},
};
use jiff::{SignedDuration, Timestamp};

use super::{Cx, Details, View, cost_cell, refused};
use crate::{
    app::work::look::Look,
    theme::Role,
    widgets::{Block, Boxed, By, Cell, Column, Entry, Item, Table},
};

const FLEET: &str = "fleet:";
const POOL: &str = "pool:";
const MODEL: &str = "model:";

/// The page before there is an answer, or with why there is none.
fn waiting<T>(look: &Look<T>) -> Vec<Item> {
    match (&look.refusal, look.said.is_some()) {
        (Some(why), _) => refused(why),
        (None, true) => Vec::new(),
        (None, false) => vec![Item::Words("Reading what there is.".to_owned(), Role::Dim)],
    }
}

/// A line about the page, what cannot be read, and the table.
fn page(
    says: &str,
    before: Vec<Item>,
    problems: &[Refusal],
    table: Option<Table>,
    cx: &Cx<'_>,
) -> View {
    let mut items = vec![Item::Words(says.to_owned(), Role::Dim)];
    items.extend(before);
    items.extend(problems.iter().flat_map(refused));
    let mut blocks = vec![Block::Boxed(Boxed::new("", items))];
    let beside = table.is_some();
    blocks.extend(table.map(|table| Block::Table(table.arranged(cx.find, cx.sort))));
    View { blocks, beside }
}

fn fact(name: &'static str, words: &str) -> Item {
    Item::Fact(name, clean(words), Role::Text)
}

fn ends_cell(end: Option<Timestamp>, cx: &Cx<'_>) -> Cell {
    match end.map(|end| end.duration_since(cx.now)) {
        Some(left) if left.is_positive() => Cell::number(span(left), left.as_secs(), Role::Text),
        Some(_) => Cell::missing("over"),
        None => Cell::missing("—"),
    }
}

fn state_cell(word: &str, role: Role, order: i128) -> Cell {
    Cell {
        text: word.to_owned(),
        role,
        by: By::Number(order),
    }
}

fn number(number: u32) -> Cell {
    Cell::number(number.to_string(), number, Role::Text)
}

fn known(amount: Option<Usd>) -> String {
    amount.map_or_else(|| "not known".to_owned(), cost)
}

pub(super) fn fleets(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.fleets;
    let says =
        "Many servers of one kind with one limit in dollars. Start one: anyrig fleets start --help";
    let Some((listed, _)) = &look.said else {
        return page(says, waiting(look), &[], None, cx);
    };
    let columns = vec![
        Column::new("State", 9, 12, 0),
        Column::new("Fleet", 8, 30, 0),
        Column::new("Wanted", 6, 6, 3).right(),
        Column::new("Running", 7, 7, 0).right(),
        Column::new("Work left", 10, 40, 1),
        Column::new("Cost so far", 11, 14, 0).right(),
        Column::new("Limit", 8, 14, 2).right(),
        Column::new("Ends", 7, 9, 0).right(),
    ];
    let entries = listed.fleets.iter().map(|one| {
        let (role, order) = match one.state {
            FleetState::Starting => (Role::Info, 0),
            FleetState::Running if one.lost > 0 => (Role::Warn, 1),
            FleetState::Running => (Role::Good, 2),
            FleetState::Ending => (Role::Info, 3),
            FleetState::Gone => (Role::Dim, 4),
        };
        let end = (one.state != FleetState::Gone).then_some(one.end);
        Entry {
            id: format!("{FLEET}{}", one.id),
            cells: vec![
                state_cell(one.state.word(), role, order),
                Cell::words(&one.name, Role::Accent),
                number(one.wanted),
                number(one.running),
                Cell::words(&one.work_left(), Role::Text),
                cost_cell(one.cost_so_far),
                Cell::number(cost(one.max_usd), one.max_usd.micros(), Role::Dim),
                ends_cell(end, cx),
            ],
            also: vec![("record", one.id.to_string())],
        }
    });
    let table = Table::new("Fleets", columns, "There was no fleet yet.").entries(entries.collect());
    page(says, waiting(look), &listed.problems, Some(table), cx)
}

pub(super) fn pools(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.pools;
    let says = "Servers that wait, so that work begins in seconds. They cost money while they wait, and the \
                background service fills a pool up again.";
    let Some((listed, _)) = &look.said else {
        return page(says, waiting(look), &[], None, cx);
    };
    let columns = vec![
        Column::new("State", 5, 12, 0),
        Column::new("Pool", 8, 30, 0),
        Column::new("Ready", 7, 9, 0).right(),
        Column::new("In use", 6, 6, 0).right(),
        Column::new("Idle limit", 10, 10, 3).right(),
        Column::new("Cost per hour", 13, 20, 0).right(),
        Column::new("Spent in 24h", 12, 14, 1).right(),
        Column::new("Limit", 8, 14, 2).right(),
    ];
    let entries = listed.pools.iter().map(|one| {
        let (role, order) = match one.state {
            PoolState::On if one.why.is_some() => (Role::Warn, 0),
            PoolState::On => (Role::Good, 1),
            PoolState::TurningOff => (Role::Info, 2),
            PoolState::Off => (Role::Dim, 3),
        };
        Entry {
            id: format!("{POOL}{}", one.name),
            cells: vec![
                state_cell(one.state.word(), role, order),
                Cell::words(&one.name, Role::Accent),
                Cell::number(
                    format!("{} of {}", one.ready, one.wanted),
                    one.ready,
                    Role::Text,
                ),
                number(one.in_use),
                Cell::words(&one.idle, Role::Dim),
                if one.state == PoolState::Off {
                    Cell::missing("—")
                } else {
                    let its = one.price_per_hour;
                    Cell::number(price(its), its.micros(), Role::Text)
                },
                if one.state == PoolState::Off {
                    Cell::missing("—")
                } else {
                    cost_cell(one.spent)
                },
                cost_cell(one.day),
            ],
            also: Vec::new(),
        }
    });
    let none = "config.toml describes no pool. See how: anyrig pools --help";
    let table = Table::new("Pools", columns, none).entries(entries.collect());
    page(says, waiting(look), &listed.problems, Some(table), cx)
}

pub(super) fn models(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.models;
    let says = "Models on rented GPUs, reached only from this computer. Start one: anyrig models start --help";
    let Some((listed, _)) = &look.said else {
        return page(says, waiting(look), &[], None, cx);
    };
    let columns = vec![
        Column::new("State", 9, 12, 0),
        Column::new("Model", 8, 30, 0),
        Column::new("Server", 8, 24, 3),
        Column::new("Address", 16, 32, 0),
        Column::new("Requests", 10, 18, 1).right(),
        Column::new("Cost so far", 11, 14, 0).right(),
        Column::new("Ends", 7, 9, 0).right(),
    ];
    let entries = listed.models.iter().map(|one| {
        let (role, order) = match one.state {
            ModelState::Silent => (Role::Bad, 0),
            ModelState::Starting | ModelState::Loading => (Role::Info, 1),
            ModelState::Answering => (Role::Good, 2),
            ModelState::Ending => (Role::Info, 3),
            ModelState::Gone => (Role::Dim, 4),
        };
        Entry {
            id: format!("{MODEL}{}", one.id),
            cells: vec![
                state_cell(one.state.word(), role, order),
                Cell::words(&one.name, Role::Accent),
                match &one.server_name {
                    Some(name) => Cell::words(name, Role::Dim),
                    None => Cell::missing("none"),
                },
                address(one),
                Cell::words(&one.requests(), Role::Text),
                cost_cell(one.cost_so_far),
                ends_cell(one.end, cx),
            ],
            also: vec![("record", one.id.to_string())],
        }
    });
    let table =
        Table::new("Models", columns, "No model was served yet.").entries(entries.collect());
    page(says, waiting(look), &listed.problems, Some(table), cx)
}

/// A way that nobody holds open is told from a model that does not answer.
fn address(model: &ModelView) -> Cell {
    match &model.address {
        Some(address) if model.is_reachable => Cell::words(address, Role::Text),
        Some(_) => Cell::words("closed", Role::Warn),
        None => Cell::missing("none yet"),
    }
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let looks = &cx.desk.looks;
    if let Some(id) = id.strip_prefix(FLEET) {
        let (listed, _) = looks.fleets.said.as_ref()?;
        let its = listed.fleets.iter().find(|one| one.id.as_str() == id)?;
        return Some(fleet(its, cx));
    }
    if let Some(name) = id.strip_prefix(POOL) {
        let (listed, _) = looks.pools.said.as_ref()?;
        return listed
            .pools
            .iter()
            .find(|one| one.name == name)
            .map(|its| pool(its, cx));
    }
    let id = id.strip_prefix(MODEL)?;
    let (listed, _) = looks.models.said.as_ref()?;
    let its = listed.models.iter().find(|one| one.id.as_str() == id)?;
    Some(model(its, cx))
}

fn warned(why: Option<&String>) -> Vec<Item> {
    let line = |why: &String| Item::Words(clean(why), Role::Warn);
    why.into_iter().map(line).collect()
}

fn fleet(its: &FleetView, cx: &Cx<'_>) -> Details {
    let mut items = warned(its.why.as_ref());
    items.extend([
        fact("State", its.state.word()),
        fact("Servers", &format!("{} of {} run", its.running, its.wanted)),
        fact(
            "Lost",
            &format!(
                "{}, and {} replaced of at most {}",
                its.lost, its.replaced, its.replaces
            ),
        ),
        fact("Work", &its.work_left()),
        fact("Cost so far", &known(its.cost_so_far)),
        fact("Never more than", &cost(its.max_usd)),
        fact(
            "Price",
            &format!("{} for all that run", price(its.price_per_hour)),
        ),
    ]);
    if its.state != FleetState::Gone {
        items.push(fact("Ends", &cx.times.when(its.end, cx.now)));
    }
    let holds = its.members.iter().filter(|one| one.holds_results);
    items.extend(holds.map(|one| {
        let says = format!(
            "What a task left on {} did not come here, so it stays until the fleet ends.",
            clean(&one.name)
        );
        Item::Words(says, Role::Warn)
    }));
    let columns = vec![
        Column::new("State", 9, 12, 0),
        Column::new("Server", 8, 30, 0),
        Column::new("Task", 5, 6, 1).right(),
        Column::new("Ends", 7, 9, 0).right(),
    ];
    let members = its.members.iter().map(|one| {
        let role = match one.state {
            MemberState::Running => Role::Good,
            MemberState::Lost | MemberState::PastItsEnd => Role::Bad,
            MemberState::Starting | MemberState::Ending => Role::Info,
            MemberState::Ended => Role::Dim,
        };
        Entry {
            id: one.id.to_string(),
            cells: vec![
                Cell::words(one.state.word(), role),
                Cell::words(&one.name, Role::Accent),
                one.task.map_or_else(|| Cell::missing("—"), number),
                match one.state {
                    MemberState::Ended | MemberState::Lost => Cell::missing("over"),
                    _ => ends_cell(one.proved_end, cx),
                },
            ],
            also: Vec::new(),
        }
    });
    let members =
        Table::new("Its servers", columns, "None was started.").entries(members.collect());
    Details {
        title: clean(&its.name),
        blocks: vec![
            Block::Boxed(Boxed::new("The fleet", items)),
            Block::Table(members),
            commands(&[
                ("anyrig fleets show", &its.name, "shows its tasks too"),
                (
                    "anyrig fleets wait",
                    &its.name,
                    "goes on until its work is done",
                ),
                ("anyrig fleets end", &its.name, "ends all of its servers"),
            ]),
        ],
    }
}

fn pool(its: &PoolView, cx: &Cx<'_>) -> Details {
    let mut items = warned(its.why.as_ref());
    let or_none =
        |text: &Option<String>, none: &str| text.clone().unwrap_or_else(|| none.to_owned());
    items.extend([
        fact("State", its.state.word()),
        fact(
            "Ready",
            &format!("{} of {}, {} starting", its.ready, its.wanted, its.starting),
        ),
        fact("In use", &its.in_use.to_string()),
        fact("Type", &or_none(&its.server_type, "chosen by its need")),
        fact("Account", &or_none(&its.account, "not said")),
        fact("Region", &or_none(&its.region, "the account's own")),
        fact("Waiting costs", &price(its.price_per_hour)),
        fact("Most in 24 hours", &known(its.day)),
        fact("Rests after", &format!("{} without a request", its.idle)),
    ]);
    items.extend(
        its.end
            .map(|end| fact("Turns itself off", &cx.times.when(end, cx.now))),
    );
    if its.state != PoolState::Off {
        items.push(fact("Spent in 24 hours", &known(its.spent)));
        items.push(fact("Of it for waiting", &known(its.spent_waiting)));
    }
    items.extend(its.open.iter().map(|open| fact("Only", open)));
    items.extend(its.waiting.iter().map(|one| {
        let end = one.proved_end.map(|end| cx.times.when(end, cx.now));
        let end = end.map_or_else(|| "starting".to_owned(), |end| format!("ends {end}"));
        Item::Point(format!("{}, {end}", clean(&one.name)))
    }));
    Details {
        title: clean(&its.name),
        blocks: vec![
            Block::Boxed(Boxed::new("The pool", items)),
            commands(&[
                ("anyrig pools on", &its.name, "shows the price and asks"),
                ("anyrig pools off", &its.name, "ends the servers that wait"),
                ("anyrig up --pool", &its.name, "takes a server from it"),
            ]),
        ],
    }
}

fn model(its: &ModelView, cx: &Cx<'_>) -> Details {
    let mut items = warned(its.why.as_ref());
    items.extend(
        its.warnings
            .iter()
            .map(|why| Item::Words(clean(why), Role::Warn)),
    );
    items.extend([
        fact("State", its.state.word()),
        fact("Runs", &its.runs.text()),
        fact("Requests", &its.requests()),
    ]);
    if let Some(address) = &its.address {
        let is_open = if its.is_reachable { "" } else { " (closed)" };
        items.push(fact("Address", &format!("{address}{is_open}")));
    }
    let cache = its.now.and_then(|now| now.cache);
    items.extend(cache.map(|full| fact("Memory for them", &format!("{:.0}% full", full * 100.0))));
    items.extend(
        its.tokens
            .map(|tokens| fact("Tokens so far", &tokens.to_string())),
    );
    if its.on_existing_server {
        items.push(fact("Its server", "was there before, and stays"));
    } else {
        items.push(fact("Cost so far", &known(its.cost_so_far)));
    }
    let each = its.price_per_million_tokens;
    items.extend(each.map(|its| fact("A million tokens", &cost(its))));
    items.extend(its.price_per_hour.map(|its| fact("Price", &price(its))));
    items.extend(
        its.price_per_day
            .map(|its| fact("A whole day costs", &cost(its))),
    );
    items.extend(its.end.map(|end| fact("Ends", &cx.times.when(end, cx.now))));
    if let Some(idle) = its.idle_seconds {
        let idle = span(SignedDuration::from_secs(idle));
        items.push(fact("Without requests", &format!("ends after {idle}")));
    }
    let job = its.job.as_ref();
    items.extend(job.map(|job| fact("Output", &format!("anyrig jobs output {job}"))));
    Details {
        title: clean(&its.name),
        blocks: vec![
            Block::Boxed(Boxed::new("The model", items)),
            commands(&[
                ("anyrig models open", &its.name, "holds the way to it open"),
                ("anyrig models show --key", &its.name, "prints its key"),
                ("anyrig models end", &its.name, "ends it with its server"),
            ]),
        ],
    }
}

fn commands(all: &[(&str, &str, &'static str)]) -> Block {
    let words = |(command, name, _): &(&str, &str, &str)| format!("{command} {}", clean(name));
    let widest = all.iter().map(|one| words(one).chars().count()).max();
    // A long command would touch what it does.
    let room = widest.unwrap_or(0) + 2;
    let line = |one: &(&str, &str, &'static str)| {
        Item::Meaning(format!("{:<room$}", words(one)), Role::Accent, one.2)
    };
    Block::Boxed(Boxed::new("In a terminal", all.iter().map(line).collect()))
}
