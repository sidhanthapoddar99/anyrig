//! The form of a new server. Its price stands below it at a place of its own, so nothing moves while the
//! person types.

use anyrig_actions::{
    ANY, covers,
    form::{Field, Wrong, how_paid},
};
use anyrig_inventory::view::Limit;
use anyrig_types::words::clean;
use ratatui::text::{Line, Span as Words};

use super::{Cx, View, jobs};
use crate::{
    app::work::{BUTTON, row_of},
    text,
    theme::Role,
    widgets::{Block, Boxed, FieldRow, Item, Row},
};

/// The facts of every start. Those about the caps follow them.
const FACTS: [&str; 3] = ["Price", "Ends by itself", "Most it can cost"];
/// The lines kept free for a sentence, so that the box stays as tall as it is.
const SAYS: usize = 2;
/// The longest part of a value that is typed now.
const ROOM: usize = 40;

pub(super) fn start(cx: &Cx<'_>) -> View {
    let mut items: Vec<_> = Field::ALL.into_iter().map(|field| row(field, cx)).collect();
    items.push(Item::Gap);
    if let Some(project) = &cx.snapshot.project {
        // It changes what a start may do, so it stands where the start is asked for.
        let says = format!("{}: {}", project.file, project.text());
        items.push(Item::Fact("Project file", clean(&says), Role::Text));
        items.push(Item::Gap);
    }
    items.push(button(cx));
    let mut blocks = vec![Block::Boxed(Boxed::new("The server", items))];
    blocks.extend(jobs::list(cx));
    View::of(blocks)
}

fn row(field: Field, cx: &Cx<'_>) -> Item {
    let theme = cx.theme;
    let filling = &cx.desk.form;
    let mut form = filling.form.clone();
    let is_typed = matches!(&filling.typing, Some((now, _)) if *now == field);
    let typed = form.text(field).cloned().unwrap_or_default();
    let dim = theme.style(Role::Dim);
    let value = if is_typed {
        Line::from(vec![
            Words::styled(text::tail(&typed, ROOM), theme.bold()),
            Words::styled("▏", theme.style(Role::Accent)),
        ])
    } else if field == Field::Capacity {
        Line::from(vec![
            Words::styled("‹ ", dim),
            Words::styled(how_paid(filling.how()), theme.style(Role::Accent)),
            Words::styled(" ›", dim),
        ])
    } else if typed.trim().is_empty() {
        Line::styled(clean(&left_out(field, cx)), dim)
    } else {
        Line::styled(clean(&typed), theme.style(Role::Accent))
    };
    let wrong = filling.wrong_at(field);
    Item::Field(FieldRow {
        id: row_of(field),
        name: field.title(),
        value,
        wrong: wrong.map(|why| format!("{}. {}", why.message, why.fix)),
    })
}

/// What counts when a field is left empty.
fn left_out(field: Field, cx: &Cx<'_>) -> String {
    let accounts = &cx.snapshot.accounts;
    let default = |key: &str| {
        let fields = &cx.snapshot.settings.fields;
        fields.iter().find(|setting| setting.field.key == key)
    };
    match field {
        Field::Account => match accounts.iter().find(|account| account.default) {
            Some(account) => format!("{}, your default", account.name),
            None if accounts.is_empty() => "you have none yet".to_owned(),
            None => "you choose".to_owned(),
        },
        Field::ServerType => "you choose".to_owned(),
        Field::Project if let Some(project) = &cx.snapshot.project => {
            format!("{}, from the project file", project.name)
        }
        Field::Labels if let Some(labels) = labels(cx) => {
            format!("{labels}, from the project file")
        }
        Field::Region if let Some((project, region)) = narrowed(cx) => {
            format!("{region}, the only one in {project}")
        }
        Field::Region if cx.desk.form.form.account == ANY => "each account's own region".to_owned(),
        Field::Region => {
            let name = &cx.desk.form.form.account;
            let mut accounts = accounts.iter();
            let account = accounts.find(|it| {
                if name.is_empty() {
                    it.default
                } else {
                    it.name == *name
                }
            });
            let region = account.and_then(|account| account.region.clone());
            region.map_or_else(
                || "the account's region".to_owned(),
                |region| format!("{region}, the account's region"),
            )
        }
        Field::Time => default("defaults.hours").map_or_else(
            || "your default".to_owned(),
            |hours| {
                let hours = super::settings::words(hours.field.kind, &hours.value);
                format!("{hours}, your default")
            },
        ),
        Field::Name => "made up from the type".to_owned(),
        Field::MaxUsd => "only your caps".to_owned(),
        Field::Count => "one".to_owned(),
        Field::AtLeast => "all of them".to_owned(),
        _ => "none".to_owned(),
    }
}

/// The project in force and the only region that it allows.
fn narrowed<'a>(cx: &Cx<'a>) -> Option<(&'a str, &'a str)> {
    let project = cx.snapshot.project.as_ref()?;
    Some((&project.name, project.region.as_deref()?))
}

fn labels(cx: &Cx<'_>) -> Option<String> {
    let project = cx.snapshot.project.as_ref()?;
    let labels = project.labels.iter();
    let labels: Vec<_> = labels
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    (!labels.is_empty()).then(|| labels.join(", "))
}

fn button(cx: &Cx<'_>) -> Item {
    let filling = &cx.desk.form;
    let (says, role) = if filling.is_empty() {
        ("choose a type first", Role::Dim)
    } else if filling.ready().is_some() {
        ("Enter shows it once more", Role::Accent)
    } else if filling.waits() {
        ("working out the price…", Role::Dim)
    } else {
        ("refused, see why", Role::Bad)
    };
    Item::Row(Row {
        id: Some(BUTTON.to_owned()),
        name: "Start it".to_owned(),
        what: "",
        value: Line::styled(says, cx.theme.style(role)),
    })
}

/// The places of what is left of each cap that covers this account, while nobody knows how much that is.
pub(crate) fn caps(limits: &[Limit], account: Option<&str>, project: Option<&str>) -> Vec<Item> {
    let covers_it = |its: &Option<String>, one| its.is_none() || its.as_deref() == one;
    let is_one =
        |limit: &&Limit| covers_it(&limit.account, account) && covers_it(&limit.project, project);
    let caps = limits.iter().filter(is_one);
    let caps = caps.filter_map(|limit| Some((limit.cap?, limit)));
    let like = caps.map(|(cap, limit)| {
        let covers = covers(
            limit.account.as_deref(),
            limit.project.as_deref(),
            limit.span,
        );
        format!("{cap} of {cap}, {covers}")
    });
    let name = |at| if at == 0 { "Left after it" } else { "" };
    like.enumerate()
        .map(|(at, like)| Item::Unknown(name(at), clean(&like)))
        .collect()
}

/// The price, the end and what is left of each cap.
pub(crate) fn costs(cx: &Cx<'_>) -> Block {
    let filling = &cx.desk.form;
    let role = if filling.ready().is_some() {
        Role::Text
    } else {
        Role::Dim
    };
    let mut items: Vec<_> = match &filling.quote {
        // An old price stays while a new one is on its way. Beside a refusal it would look like the reason.
        Some(quote) if filling.wrong.is_none() || filling.waits() => {
            let facts = quote.facts.iter();
            facts
                .map(|fact| Item::Fact(fact.name, clean(&fact.value), role))
                .collect()
        }
        _ => {
            let account = &filling.form.account;
            let mut accounts = cx.snapshot.accounts.iter();
            let account =
                accounts.find(|it| it.name == *account || account.is_empty() && it.default);
            let account = account.map(|it| it.name.as_str());
            let facts = FACTS.map(|name| Item::Unknown(name, String::new()));
            let project = cx.snapshot.project.as_ref().map(|it| it.name.as_str());
            let left = caps(&cx.snapshot.limits, account, project);
            facts.into_iter().chain(left).collect()
        }
    };
    let (says, role) = says(cx);
    items.push(Item::Kept(says, role, SAYS));
    let note = if filling.waits() {
        "working it out…"
    } else {
        ""
    };
    Block::Boxed(Boxed::new("What it costs", items).note(note))
}

/// The sentence below the numbers: why there is no price, what to know, or what the selected field takes.
fn says(cx: &Cx<'_>) -> (String, Role) {
    let filling = &cx.desk.form;
    if let Some(Wrong {
        field: None,
        refusal,
    }) = &filling.wrong
    {
        return (format!("▲ {}. {}", refusal.message, refusal.fix), Role::Bad);
    }
    if let Some(note) = filling.ready().and_then(|quote| quote.note.clone()) {
        return (format!("▲ {note}"), Role::Warn);
    }
    if let Some(why) = filling.ready().and_then(|quote| quote.why.clone()) {
        return (clean(&why), Role::Text);
    }
    let field = Field::ALL
        .into_iter()
        .find(|field| cx.selected == Some(row_of(*field).as_str()));
    let says = field.map_or(
        "Nothing starts before you have seen all of it and pressed y.",
        Field::help,
    );
    (says.to_owned(), Role::Dim)
}
