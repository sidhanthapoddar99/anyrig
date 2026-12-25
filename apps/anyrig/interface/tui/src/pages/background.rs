//! The commands that go on without a terminal. The page looks at their servers when it opens and on `r`. Stopping
//! one stays with the command line, which asks for its ID, because no single key may end work.

use anyrig_jobs::{Came, JobLine, JobShown, JobState};
use anyrig_types::{
    server::EndedHow,
    words::{bytes, clean, cost, span},
};
use jiff::SignedDuration;

use super::{Cx, Details, View, asked, project_cell, refused, time_cell};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, By, Cell, Column, Entry, Item, Table},
};

pub(super) fn jobs(cx: &Cx<'_>) -> View {
    let look = &cx.desk.looks.background;
    let mut items = asked(look, "Asking the servers how their jobs stand.", cx);
    let Some((all, _)) = &look.said else {
        return View::of(vec![Block::Boxed(Boxed::new("", items))]);
    };
    items.extend(all.damaged.iter().flat_map(refused));
    let columns = vec![
        Column::new("State", 14, 34, 0),
        Column::new("Job", 14, 44, 0),
        Column::new("Server", 8, 26, 3),
        Column::new("Project", 6, 18, 5),
        Column::new("Took", 8, 8, 1).right(),
        Column::new("Started", 18, 18, 2),
        Column::new("Last line", 12, 44, 4),
    ];
    let none = "No background job yet. Start one on a server of its own: anyrig jobs start --type <type> -- <command>";
    let entries = all.jobs.iter().map(|one| entry(&one.line, cx));
    let table = Table::new("Background jobs", columns, none).entries(entries.collect());
    View {
        blocks: vec![
            Block::Boxed(Boxed::new("", items)),
            Block::Table(table.arranged(cx.find, cx.sort)),
        ],
        beside: true,
    }
}

/// How a job stands, by its sign and word. What nobody has heard of lately is never shown as sure.
fn state(line: &JobLine) -> (String, Role, i128) {
    let words = clean(&line.state_words);
    match (line.state, line.exit_code) {
        _ if line.is_old => (format!("? {words}, not seen lately"), Role::Warn, 2),
        (JobState::Ended, Some(0)) => (format!("✓ {words}"), Role::Good, 0),
        (JobState::Ended, Some(_)) => (format!("✗ {words}"), Role::Bad, 3),
        (JobState::Running | JobState::Starting | JobState::Waiting, _) => {
            (format!("● {words}"), Role::Info, 1)
        }
        (JobState::Stopped, _) => (format!("✓ {words}"), Role::Dim, 0),
        _ => (format!("? {words}"), Role::Warn, 2),
    }
}

fn entry(line: &JobLine, cx: &Cx<'_>) -> Entry {
    let (word, role, order) = state(line);
    Entry {
        id: line.id.clone(),
        cells: vec![
            Cell {
                text: word,
                role,
                by: By::Number(order),
            },
            Cell::words(&line.name, Role::Accent),
            line.server_name.as_deref().map_or_else(
                || Cell::missing("none"),
                |name| Cell::words(name, Role::Dim),
            ),
            project_cell(line.project.as_deref()),
            line.seconds.map_or_else(
                || Cell::missing("not known"),
                |it| Cell::number(span(SignedDuration::from_secs(it)), it, Role::Text),
            ),
            line.started_at
                .map_or_else(|| Cell::missing("not yet"), |at| time_cell(at, cx)),
            Cell::words(&line.last_line, Role::Dim),
        ],
        also: vec![("record", line.id.clone())],
    }
}

pub(super) fn details(id: &str, cx: &Cx<'_>) -> Option<Details> {
    let (all, _) = cx.desk.looks.background.said.as_ref()?;
    let one = all.jobs.iter().find(|one| one.line.id == id)?;
    let (word, role, _) = state(&one.line);
    let mut blocks = vec![Block::Boxed(Boxed::new(
        "Job",
        facts(one, (word, role), cx),
    ))];
    if let Some(why) = &one.job.problem {
        blocks.push(Block::Boxed(Boxed::new("The last look", refused(why))));
    }
    let mut ways = vec![Item::Words(
        format!("Its output: anyrig jobs output {id} --follow"),
        Role::Text,
    )];
    if !one.line.state.is_over() && one.line.is_ours {
        ways.push(Item::Words(
            format!("Stop it: anyrig jobs stop {id}"),
            Role::Text,
        ));
    }
    if one.saves.iter().any(anyrig_jobs::Save::is_whole) {
        ways.push(Item::Words(
            format!("Bring its last save here: anyrig jobs fetch {id}"),
            Role::Text,
        ));
    }
    blocks.push(Block::Boxed(Boxed::new("In a terminal", ways)));
    Some(Details {
        title: clean(&one.line.name),
        blocks,
    })
}

fn facts(one: &JobShown, (word, role): (String, Role), cx: &Cx<'_>) -> Vec<Item> {
    let (line, job) = (&one.line, &one.job);
    let fact = |name, words: &str| Item::Fact(name, clean(words), Role::Text);
    let server = line.server_name.as_deref().unwrap_or("none");
    let mut items = vec![
        Item::Fact("State", word, role),
        fact("Command", &job.command.join(" ")),
        fact("Server", server),
    ];
    items.extend(one.lost.iter().map(|lost| {
        let name = lost.name.as_deref().unwrap_or(&lost.id);
        let how = lost.ended_how.map_or("not known", EndedHow::words);
        fact("Server before", &format!("{name}, ended: {how}"))
    }));
    for (name, at) in [
        ("Started", line.started_at),
        ("Ended", line.ended_at),
        ("Last seen", line.seen_at),
        ("Saving works until", job.saves_until),
    ] {
        items.extend(at.map(|at| fact(name, &cx.times.whole(at))));
    }
    items.extend(
        one.server_ends_at
            .map(|end| fact("Server ends", &cx.times.whole(end))),
    );
    let spent = one.cost_so_far.map_or_else(|| "not known".to_owned(), cost);
    items.push(fact("Cost so far", &spent));
    let brought = |here, there| format!("{} of {}", bytes(here), bytes(there));
    items.push(fact("Output here", &brought(job.out.here, job.out.there)));
    items.push(fact("Errors here", &brought(job.err.here, job.err.there)));
    items.extend(job.no_room.iter().map(|why| fact("Not all of it", why)));
    for wanted in &job.pulls {
        let says = match (wanted.came, &wanted.why) {
            (Came::Whole, _) => format!("{} is at {}", wanted.from, wanted.to),
            (_, Some(why)) => format!("{}: {why}", wanted.from),
            _ => format!("{} is not here yet", wanted.from),
        };
        items.push(fact("File", &says));
    }
    if let Some(save) = one.saves.iter().find(|save| save.is_whole()) {
        let when = cx.times.when(save.made_at, cx.now);
        items.push(fact("Last save", &format!("{when}, {}", bytes(save.bytes))));
    }
    if !line.last_line.is_empty() {
        items.push(fact("Last line", &line.last_line));
    }
    items.push(fact("Record", &line.id));
    items
}
