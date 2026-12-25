//! The project file that is in force in the folder where this program was started.

use anyrig_config::Project;
use anyrig_types::{
    cause::Cause,
    words::{clean, count},
};
use ratatui::text::Line;

use super::{Cx, View, refused};
use crate::{
    theme::Role,
    widgets::{Block, Boxed, Item},
};

pub(super) fn project(cx: &Cx<'_>) -> View {
    let mut problems = cx.snapshot.problems.iter().map(|problem| &problem.refusal);
    let first = match (
        &cx.snapshot.project,
        problems.find(|why| why.cause == Cause::Project),
    ) {
        (Some(project), _) => in_force(project),
        (None, Some(why)) => {
            let mut items = refused(why);
            let says =
                "Nothing starts from this folder until that is corrected. What runs can be ended.";
            items.push(Item::Words(says.to_owned(), Role::Text));
            Boxed::new("The project file cannot be used", items)
        }
        (None, None) => {
            let says = "There is no anyrig.toml in the folder where you opened anyrig, or above it. Your own \
                        settings alone count, and no program can start a server there.";
            Boxed::new(
                "No project file",
                vec![Item::Words(says.to_owned(), Role::Text)],
            )
        }
    };
    View::of(vec![Block::Boxed(first), about(), example(cx)])
}

fn in_force(project: &Project) -> Boxed {
    let fact = |name, words: String| Item::Fact(name, clean(&words), Role::Text);
    let none = |text: Option<String>, else_: &str| text.unwrap_or_else(|| else_.to_owned());
    let providers = if project.providers.is_empty() {
        "none, so nothing can start".to_owned()
    } else {
        format!("only {}", project.providers.join(" and "))
    };
    let region = project
        .region
        .as_ref()
        .map(|region| format!("only {region}"));
    let image = project
        .image
        .as_ref()
        .map(|image| format!("the newest {image} of your own"));
    let day = project
        .day
        .map(|day| format!("at most {day} in 24 hours, for this project"));
    let hours = project
        .hours
        .map(|hours| format!("within {}", count(hours as usize, "hour")));
    let labels = project.labels.iter();
    let labels: Vec<_> = labels
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let labels = (!labels.is_empty()).then(|| labels.join(", "));
    let items = vec![
        fact("The file", project.file.clone()),
        fact("Project", project.name.clone()),
        fact("Providers", providers),
        fact("Region", none(region, "any")),
        fact("Image", none(image, "a plain system")),
        fact("Dollars a day", none(day, "only your own caps")),
        fact("End", none(hours, "only your own longest time")),
        fact("Labels", none(labels, "none")),
    ];
    Boxed::new("In force here", items)
}

fn about() -> Block {
    let points = [
        "It counts in its folder and in every folder below. It only ever allows less than your own settings.",
        "A program needs one before it can start a server, so that no project starts any without saying so.",
        "It never holds a login, an address or a command. anyrig refuses the file then.",
    ];
    let points = points.map(|point| Item::Point(point.to_owned()));
    Block::Boxed(Boxed::new("What it does", points.into()))
}

fn example(cx: &Cx<'_>) -> Block {
    let lines = [
        "name = \"loom\"            # every server from here belongs to it",
        "providers = [\"aws\"]      # the only ones it may use",
        "region = \"us-east-1\"     # the only one, may be left out",
        "[caps]",
        "day = 5                  # dollars in 24 hours, for this project",
        "hours = 4                # the latest end of a server",
        "[labels]",
        "team = \"red\"             # on every server from here",
    ];
    let style = cx.theme.style(Role::Text);
    let line = |line: &str| Item::Line(Line::styled(format!("  {line}"), style));
    let items = lines.iter().map(|text| line(text)).collect();
    Block::Boxed(Boxed::new("What can stand in anyrig.toml", items))
}
