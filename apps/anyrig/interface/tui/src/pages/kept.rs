//! What stays at the providers without a server: buckets, snapshots and images. And the container registries, which
//! anyrig only looks at.

use anyrig_actions::kept::registry::{Registry, Repository};
use anyrig_inventory::view::KeptView;
use anyrig_types::{
    kept::{KeptState, What},
    words::{bytes, clean, cost, span},
};

use super::{Cx, Details, View, asked, project_cell, time_cell};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, By, Cell, Column, Entry, Item, Table},
};

const REPOSITORY: &str = "repository:";

/// The table of one kind, and how to make one.
pub(super) fn list(what: What, cx: &Cx<'_>) -> View {
    let (title, none, make) = match what {
        What::Bucket => (
            "Buckets",
            "anyrig keeps no bucket.",
            "Make one with: anyrig bucket make NAME. Copy with: anyrig bucket copy FROM TO",
        ),
        What::Snapshot => (
            "Snapshots",
            "anyrig keeps no snapshot.",
            "Make one with: anyrig snapshot make SERVER. Start from it with: anyrig up --from NAME",
        ),
        What::Image => (
            "Images",
            "anyrig keeps no image.",
            "Build one with: anyrig image build NAME. Start from it with: anyrig up --image NAME",
        ),
    };
    let mut columns = vec![
        Column::new("Name", 12, 30, 0),
        Column::new("State", 11, 18, 0),
        Column::new("Size", 8, 16, 1).right(),
        Column::new("Per month", 9, 11, 0).right(),
        Column::new("Date", 8, 18, 0).right(),
        Column::new(if what == What::Bucket { "For" } else { "From" }, 6, 20, 3),
        Column::new("Project", 7, 18, 6),
        Column::new("Account", 7, 18, 4),
        Column::new("Region", 8, 16, 5),
        Column::new("Made", 18, 18, 7),
    ];
    if what == What::Image {
        columns[5] = Column::new("Tried", 6, 9, 3);
    }
    let its = cx.snapshot.kept.iter().filter(|one| one.what == what);
    let table = Table::new(title, columns, none).entries(its.map(|one| entry(one, cx)).collect());
    let after = vec![Block::Boxed(Boxed::new(
        "",
        vec![Item::Words(make.to_owned(), Role::Dim)],
    ))];
    View::table(table, cx, after)
}

fn state(one: &KeptView) -> (String, Role, i128) {
    let word = one.state.word();
    match one.state {
        KeptState::Ready => (format!("● {word}"), Role::Good, 0),
        KeptState::Wanted | KeptState::Making => (format!("◌ {word}"), Role::Info, 1),
        KeptState::Ending => (format!("◌ {word}"), Role::Warn, 2),
        KeptState::Gone => (format!("○ {word}"), Role::Dim, 3),
    }
}

/// How large it is. Before anybody has read it, what it counts as, because that is what its cost comes from.
fn size(one: &KeptView) -> String {
    match one.bytes {
        Some(its) if one.size_is_most => format!("at most {}", bytes(its)),
        Some(its) => bytes(its),
        None => format!("counts as {}", bytes(one.counts_as)),
    }
}

/// When it goes, or when somebody has to look at it.
fn date(one: &KeptView, cx: &Cx<'_>) -> Cell {
    if !one.open {
        return Cell::missing("—");
    }
    let left = one.delete_on.duration_since(cx.now);
    let words = if left.is_positive() {
        format!("in {}", span(left))
    } else {
        format!("{} ago", span(left.abs()))
    };
    let role = match (one.is_past, one.is_soon) {
        (true, _) => Role::Bad,
        (_, true) => Role::Warn,
        _ => Role::Text,
    };
    Cell::number(words, left.as_secs(), role)
}

/// The name of the server that it came from.
fn from(one: &KeptView, cx: &Cx<'_>) -> Option<String> {
    let id = one.of.as_ref()?;
    let mut servers = cx.snapshot.servers.iter();
    let name = servers.find(|server| server.id == *id);
    Some(name.map_or_else(|| id.to_string(), |server| clean(&server.name)))
}

fn entry(one: &KeptView, cx: &Cx<'_>) -> Entry {
    let (word, role, order) = state(one);
    let about = match (one.what, one.use_for) {
        (What::Bucket, Some(what)) => Cell::words(what.word(), Role::Dim),
        (What::Image, _) => match one.built.as_ref().map(|built| built.is_tried) {
            Some(true) => Cell::words("yes", Role::Good),
            Some(false) => Cell::words("not yet", Role::Warn),
            None => Cell::missing("no recipe"),
        },
        _ => match from(one, cx) {
            Some(name) => Cell::words(&name, Role::Dim),
            None => Cell::missing("—"),
        },
    };
    Entry {
        id: one.id.to_string(),
        cells: vec![
            Cell::words(&one.name, Role::Accent),
            Cell {
                text: word,
                role,
                by: By::Number(order),
            },
            Cell::number(size(one), one.counts_as, Role::Text),
            Cell::number(cost(one.per_month), one.per_month.micros(), Role::Text),
            date(one, cx),
            about,
            project_cell(one.project.as_deref()),
            Cell::words(one.account.as_deref().unwrap_or(&one.profile), Role::Dim),
            Cell::words(&one.region, Role::Dim),
            time_cell(one.created_at, cx),
        ],
        also: vec![
            ("provider", one.provider.clone()),
            ("provider's ID", one.provider_id.clone().unwrap_or_default()),
            ("record", one.id.to_string()),
        ],
    }
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let one = cx.snapshot.kept.iter().find(|one| one.id.as_str() == id)?;
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let time = |at| cx.times.when(at, cx.now);
    let (word, role, _) = state(one);
    let mut items = vec![
        Item::Fact("State", word, role),
        fact("Size", &size(one)),
        fact("Costs per month", &cost(one.per_month)),
        fact("Costs until now", &cost(one.cost_so_far)),
        fact(
            "Price",
            &format!("{} for a GiB in a month", cost(one.per_gib_month)),
        ),
    ];
    items.extend(one.read_at.map(|at| fact("Size read", &time(at))));
    if one.open {
        let what = if one.goes_at_its_date {
            "Deleted on"
        } else {
            "Look at it on"
        };
        items.push(fact(what, &time(one.delete_on)));
    }
    items.extend(one.gone_at.map(|at| fact("Gone", &time(at))));
    items.push(fact("Made", &time(one.created_at)));
    items.extend(from(one, cx).map(|name| fact("From the server", &name)));
    items.extend(one.arch.iter().map(|arch| fact("Processor", arch)));
    items.extend(
        one.disk_gib
            .map(|gib| fact("Needs a disk of", &format!("{gib} GiB"))),
    );
    if let Some(built) = &one.built {
        let tried = if built.is_tried { "yes" } else { "not yet" };
        items.push(fact("Built from", &built.list_name));
        items.push(fact("Tried with a server", tried));
    }
    items.push(fact("Project", one.project.as_deref().unwrap_or("none")));
    let account = one
        .account
        .as_deref()
        .unwrap_or("not in the config any more");
    items.push(fact("Account", &format!("{account} at {}", one.provider)));
    items.push(fact("Region", &one.region));
    items.extend(one.provider_id.iter().map(|id| fact("Provider's ID", id)));
    items.push(fact("Record", one.id.as_str()));
    let mut blocks = vec![Block::Boxed(Boxed::new("What is known of it", items))];
    if one.open && !one.goes_at_its_date {
        blocks.push(Block::Boxed(Boxed::new(
            "What happens at its date",
            vec![Item::Words(
                "Nothing is deleted. anyrig says that the date has come, and the files go on costing money until \
                 you delete the bucket."
                    .to_owned(),
                Role::Text,
            )],
        )));
    }
    Some(Details {
        title: clean(&one.name),
        blocks,
    })
}

fn repository_id(its: &Registry, one: &Repository) -> String {
    format!("{REPOSITORY}{}/{}", its.account, one.name)
}

pub(super) fn registries(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.registries;
    let mut items = vec![Item::Words(
        "This page only looks. Delete old images with the provider's own tool.".to_owned(),
        Role::Dim,
    )];
    items.extend(asked(
        look,
        "Asking your accounts for their registries.",
        cx,
    ));
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    for its in all {
        if let Some(why) = &its.problem {
            let words = format!("▲ {}: {}. {}", clean(&its.account), why.message, why.fix);
            items.push(Item::Words(words, Role::Warn));
        }
    }
    let columns = vec![
        Column::new("Repository", 14, 40, 0),
        Column::new("Images", 6, 8, 1).right(),
        Column::new("Size", 8, 12, 0).right(),
        Column::new("Newest", 18, 18, 2),
        Column::new("Oldest", 18, 18, 4),
        Column::new("Account", 7, 18, 3),
    ];
    let time =
        |at: Option<_>| at.map_or_else(|| Cell::missing("not known"), |at| time_cell(at, cx));
    let entries = all.iter().flat_map(|its| {
        its.repositories.iter().map(move |one| Entry {
            id: repository_id(its, one),
            cells: vec![
                Cell::words(&one.name, Role::Accent),
                Cell::number(one.images.to_string(), one.images as i128, Role::Text),
                one.bytes.map_or_else(
                    || Cell::missing("not known"),
                    |its| Cell::number(bytes(its), its, Role::Text),
                ),
                time(one.newest),
                time(one.oldest),
                Cell::words(&its.account, Role::Dim),
            ],
            also: vec![("provider", its.provider.clone())],
        })
    });
    let table = Table::new("Repositories", columns, "No container image was seen.");
    let table = table.entries(entries.collect());
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
        ],
        beside: false,
    }
}
