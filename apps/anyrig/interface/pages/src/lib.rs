//! The pages of anyrig, written down once. The terminal UI and the web app both build their menus from
//! this list, so a page has the same name, the same place and the same purpose in both.
//!
//! A page that is not built yet stands here too, with what it will hold. Both faces draw it from this
//! description alone, and never with an invented number.

mod connect;
mod home;
mod money;
mod work;

use schemars::JsonSchema;
use serde::Serialize;

/// One entry of the main menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Section {
    /// The first part of the address, such as `servers`.
    pub id: &'static str,
    pub title: &'static str,
    /// The heading it stands under. Empty for those at the top.
    pub group: &'static str,
    /// The key that opens it in the terminal.
    pub key: char,
    /// Never empty. The first one opens with the section.
    pub pages: &'static [Page],
}

/// One page of a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Page {
    /// The second part of the address, such as `running`.
    pub id: &'static str,
    pub title: &'static str,
    /// The question the page answers. It stands beside the title.
    pub question: &'static str,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case", tag = "is")]
pub enum State {
    /// It works.
    Ready,
    /// It is planned.
    Planned(Plan),
}

/// What a page that is not built yet will hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Plan {
    /// The phase of the work that builds it, from 1.
    pub phase: u8,
    /// Two or three plain sentences: what a person will be able to do here.
    pub says: &'static [&'static str],
    pub parts: &'static [Part],
}

/// One box of a planned page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Part {
    /// A list, by the names of its columns.
    Table {
        title: &'static str,
        columns: &'static [&'static str],
    },
    /// Settings, each with the value it will start with.
    Settings {
        title: &'static str,
        rows: &'static [Row],
    },
    /// Settings with one switch per column, such as "direct" and "indirect".
    Switches {
        title: &'static str,
        columns: &'static [&'static str],
        rows: &'static [Row],
    },
    /// Facts that fit no table.
    Points {
        title: &'static str,
        points: &'static [&'static str],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Row {
    pub name: &'static str,
    pub what: &'static str,
    /// The value it will start with, one for each column of a table of switches.
    pub starts: &'static [&'static str],
}

/// The whole menu, in its order.
pub const SECTIONS: &[Section] = &[
    home::OVERVIEW,
    work::SERVERS,
    work::RUNS,
    work::STORAGE,
    money::SPENDING,
    money::CATALOG,
    connect::ACCOUNTS,
    connect::NODES,
    connect::INTEGRATIONS,
    home::SETTINGS,
    home::HEALTH,
    home::HELP,
];

/// What each phase of the work is called. The first one is phase 1.
pub const PHASES: &[&str] = &[
    "single node",
    "cloud infra 2",
    "billing and analytics",
    "security and checks",
    "integrations",
    "multi node",
];

/// What a phase of the work is called, by its number.
pub fn phase(number: u8) -> &'static str {
    let at = usize::from(number).checked_sub(1);
    at.and_then(|at| PHASES.get(at)).copied().unwrap_or("later")
}

/// Finds a page by its address: `servers`, `servers/past` or `/servers/past`.
pub fn find(address: &str) -> Option<(&'static Section, &'static Page)> {
    let mut words = address.trim_matches('/').split('/');
    let (section, page) = (words.next()?, words.next());
    if words.next().is_some() {
        return None;
    }
    let section = SECTIONS.iter().find(|one| one.id == section)?;
    let page = match page {
        None => section.pages.first()?,
        Some(id) => section.pages.iter().find(|one| one.id == id)?,
    };
    Some((section, page))
}

const fn ready(id: &'static str, title: &'static str, question: &'static str) -> Page {
    Page {
        id,
        title,
        question,
        state: State::Ready,
    }
}

const fn row(name: &'static str, what: &'static str, starts: &'static [&'static str]) -> Row {
    Row { name, what, starts }
}

#[cfg(test)]
mod tests;
