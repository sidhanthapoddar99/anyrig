//! Turns what there is into the blocks of each page. The titles and questions come from the shared list
//! of pages, and every number comes from the snapshot as it stands there.

mod accounts;
mod allowed;
mod background;
mod catalog;
pub(crate) mod choose;
mod fleets;
pub(crate) mod groups;
mod help;
mod holdings;
pub(crate) mod jobs;
mod kept;
mod money;
mod node;
mod overview;
mod own_servers;
mod planned;
pub(crate) mod prices;
mod problems;
mod project;
mod regions;
mod runs;
mod samples;
mod server;
mod servers;
mod service;
pub(crate) mod settings;
pub(crate) mod spending;
pub(crate) mod start;
mod usage;

use anyrig_inventory::view::Snapshot;
use anyrig_pages::{Page, Section, State};
use anyrig_types::{
    cause::{Cause, Refusal},
    kept::What,
    money::Usd,
    words::Times,
};
use jiff::Timestamp;

use crate::{
    app::work::{Desk, look::Look},
    theme::{Role, Theme},
    widgets::{Block, Boxed, Cell, Item, Table},
};

/// What a page may look at.
pub(crate) struct Cx<'a> {
    pub(crate) theme: Theme,
    pub(crate) now: Timestamp,
    pub(crate) times: Times,
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) desk: &'a Desk,
    /// The ID of the selected row.
    pub(crate) selected: Option<&'a str>,
    /// The ID of the opened row, when the page is about one.
    pub(crate) opened: Option<&'a str>,
    pub(crate) find: &'a str,
    pub(crate) sort: Option<(usize, bool)>,
}

/// What stands on a page.
#[derive(Default)]
pub(crate) struct View {
    pub(crate) blocks: Vec<Block>,
    /// Whether the details of the selected row may stand beside it.
    pub(crate) beside: bool,
}

/// One thing with everything that is known of it.
pub(crate) struct Details {
    pub(crate) title: String,
    pub(crate) blocks: Vec<Block>,
}

impl View {
    fn of(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            ..Self::default()
        }
    }

    /// A page that is one table, with what follows it.
    fn table(table: Table, cx: &Cx<'_>, after: Vec<Block>) -> Self {
        let mut blocks = vec![Block::Table(table.arranged(cx.find, cx.sort))];
        blocks.extend(after);
        Self {
            blocks,
            beside: true,
        }
    }
}

/// A page that needs nothing from the home: a planned one.
pub(crate) fn planned(page: &Page, theme: Theme) -> Option<View> {
    match page.state {
        State::Planned(plan) => Some(View::of(planned::blocks(&plan, theme))),
        State::Ready => None,
    }
}

/// The help stands even when nothing can be read.
pub(crate) fn help(snapshot: Option<&Snapshot>) -> View {
    View::of(help::blocks(snapshot))
}

/// Nothing was read yet, or nothing can be.
pub(crate) fn without(failure: Option<&Refusal>) -> View {
    let items = match failure {
        None => vec![Item::Words("Reading what there is.".to_owned(), Role::Dim)],
        Some(refusal) => refused(refusal),
    };
    View::of(vec![Block::Boxed(Boxed::new("", items))])
}

pub(crate) fn view(section: &Section, page: &Page, cx: &Cx<'_>) -> View {
    match (section.id, page.id) {
        ("servers", "running") => servers::running(cx),
        ("servers", "past") => servers::past(cx),
        ("servers", "start") => start::start(cx),
        ("servers", "all") => holdings::everything(cx),
        ("servers", "groups") => groups::groups(cx),
        ("servers", "use") => usage::servers(cx),
        ("servers", "fleets") => fleets::fleets(cx),
        ("servers", "pools") => fleets::pools(cx),
        ("servers", "models") => fleets::models(cx),
        ("runs", "commands") => runs::commands(cx),
        ("runs", "copies") => runs::copies(cx),
        ("storage", "buckets") => kept::list(What::Bucket, cx),
        ("storage", "snapshots") => kept::list(What::Snapshot, cx),
        ("storage", "images") => kept::list(What::Image, cx),
        ("storage", "registries") => kept::registries(cx),
        ("runs", "jobs") => background::jobs(cx),
        ("spending", "cost") => spending::cost(cx),
        ("spending", "limits") => spending::limits(cx),
        ("catalog", "types") => catalog::types(cx),
        ("catalog", "regions") => regions::regions(cx),
        ("catalog", "prices") => prices::prices(cx),
        ("catalog", "choose") => choose::choose(cx),
        ("catalog", "quotas") => allowed::quotas(cx),
        ("catalog", "reserved") => allowed::reserved(cx),
        ("spending", "bill") => money::bill::bill(cx),
        ("spending", "credits") => money::credits::credits(cx),
        ("spending", "still-billing") => money::still::still(cx),
        ("spending", "reports") => money::report::report(cx),
        ("accounts", "cloud") => accounts::cloud(cx),
        ("accounts", "own-servers") => own_servers::list(cx),
        ("nodes", _) => node::this_computer(cx),
        ("settings", "in-force") => settings::in_force(cx),
        ("settings", "project") => project::project(cx),
        ("settings", page) => settings::fields(page, cx),
        ("health", "service") => service::service(cx),
        ("health", _) => problems::problems(cx),
        _ => overview::overview(cx),
    }
}

/// Everything about the row with this ID, when there is more to say than the row does.
pub(crate) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    server::details(id, cx)
        .or_else(|| groups::details(id, cx))
        .or_else(|| jobs::details(id, cx))
        .or_else(|| runs::run_details(id, cx))
        .or_else(|| runs::copy_details(id, cx))
        .or_else(|| accounts::details(id, cx))
        .or_else(|| catalog::details(id, cx))
        .or_else(|| holdings::details(id, cx))
        .or_else(|| allowed::details(id, cx))
        .or_else(|| kept::details(id, cx))
        .or_else(|| money::bill::details(id, cx))
        .or_else(|| money::credits::details(id, cx))
        .or_else(|| money::still::details(id, cx))
        .or_else(|| background::details(id, cx))
        .or_else(|| fleets::details(id, cx))
}

/// What went wrong, and what to do about it.
pub(crate) fn refused(refusal: &Refusal) -> Vec<Item> {
    vec![
        Item::Words(format!("▲ {}", refusal.message), Role::Bad),
        Item::Words(format!("To fix it: {}", refusal.fix), Role::Text),
    ]
}

/// How old the answer of the providers is, or that they are asked now, or why there is none.
fn asked<T>(look: &Look<T>, now: &str, cx: &Cx<'_>) -> Vec<Item> {
    let mut items = match (&look.refusal, look.waits()) {
        (_, true) => vec![Item::Words(now.to_owned(), Role::Accent)],
        (Some(why), false) => refused(why),
        (None, false) => Vec::new(),
    };
    if let Some((_, at)) = &look.said {
        let age = cx.now.duration_since(*at);
        let when = if age.as_mins() < 1 {
            "just now".to_owned()
        } else {
            format!("{} ago", anyrig_types::words::span(age))
        };
        let old = if look.refusal.is_some() {
            " What stands below is the answer before."
        } else {
            ""
        };
        items.push(Item::Words(
            format!("Asked {when}. r asks again.{old}"),
            Role::Dim,
        ));
    }
    items
}

/// Says that a list is an old one, and why, when it is.
fn old(account: &str, why: Option<&str>) -> Option<Item> {
    let account = anyrig_types::words::clean(account);
    let words = why.map(|why| format!("▲ The list of {account} is an old one. {why}"));
    words.map(|words| Item::Words(words, Role::Warn))
}

/// The error in the config file, when there is one. Caps and accounts are then not known, which is not the
/// same as having none.
fn config_error<'a>(cx: &Cx<'a>) -> Option<&'a Refusal> {
    let mut refusals = cx.snapshot.problems.iter().map(|problem| &problem.refusal);
    refusals.find(|refusal| refusal.cause == Cause::Config)
}

fn config_warning(cx: &Cx<'_>, what: &str) -> Option<Block> {
    let mut items = vec![Item::Words(what.to_owned(), Role::Text)];
    items.extend(refused(config_error(cx)?));
    Some(Block::Boxed(Boxed::new(
        "The settings cannot be read",
        items,
    )))
}

/// A cost, or that it is only the least it can be.
fn sum(amount: Usd, at_least: bool) -> String {
    let cost = anyrig_types::words::cost(amount);
    if at_least {
        format!("at least {cost}")
    } else {
        cost
    }
}

/// What all open servers cost together. One whose record cannot be read is missing from it.
fn per_hour(cx: &Cx<'_>) -> String {
    let spending = &cx.snapshot.spending;
    let price = anyrig_types::words::price(spending.per_hour);
    if spending.open_at_least {
        format!("at least {price}")
    } else {
        price
    }
}

fn cost_cell(cost: Option<Usd>) -> Cell {
    cost.map_or_else(
        || Cell::missing("not known"),
        |cost| Cell::number(anyrig_types::words::cost(cost), cost.micros(), Role::Text),
    )
}

/// Newest first, as a page gives its rows.
fn time_cell(at: Timestamp, cx: &Cx<'_>) -> Cell {
    let words = cx.times.when(at, cx.now);
    Cell::number(words, at.as_millisecond(), Role::Dim)
}

fn project_cell(project: Option<&str>) -> Cell {
    project.map_or_else(|| Cell::missing("—"), |it| Cell::words(it, Role::Dim))
}

/// Lines for the config file, as a person writes them there.
fn lines_for_the_file(title: &str, says: &str, lines: &[&str], cx: &Cx<'_>) -> Block {
    let mut items = vec![Item::Words(says.to_owned(), Role::Dim), Item::Gap];
    items.extend(lines.iter().map(|line| {
        Item::Line(ratatui::text::Line::styled(
            format!("  {line}"),
            cx.theme.style(Role::Text),
        ))
    }));
    items.push(Item::Gap);
    let file = anyrig_types::words::clean(&cx.snapshot.settings.file);
    items.push(Item::Fact("The file", file, Role::Text));
    Block::Boxed(Boxed::new(title, items))
}
