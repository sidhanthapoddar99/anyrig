//! The settings a person can change on a screen. Accounts and own servers are tables with names of the
//! person's own, so those are written in the file by hand.

use schemars::JsonSchema;
use serde::Serialize;

/// The colours of the terminal UI. `auto` follows the terminal's own background.
pub const THEMES: &[&str] = &["auto", "dark", "light"];
/// How a time of day is written.
pub const CLOCKS: &[&str] = &["24-hour", "12-hour"];

/// What a setting takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case", tag = "is")]
pub enum Kind {
    Switch,
    /// One of these words.
    Choice {
        of: &'static [&'static str],
    },
    /// A whole number of hours, from 1.
    Hours {
        most: u32,
    },
    /// US dollars, such as `20` or `0.35`. Nothing means no limit.
    Dollars,
    /// The name of an account in the file, or nothing.
    Account,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Field {
    /// Its place in the file, such as `caps.day`.
    pub key: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    /// The heading it stands under.
    pub group: &'static str,
    #[serde(flatten)]
    pub kind: Kind,
}

const fn field(
    group: &'static str,
    key: &'static str,
    title: &'static str,
    what: &'static str,
    kind: Kind,
) -> Field {
    Field {
        key,
        title,
        what,
        group,
        kind,
    }
}

/// In the order a screen shows them.
pub const FIELDS: &[Field] = &[
    field(
        "Terminal",
        "tui.theme",
        "Colours",
        "The colours of the terminal UI. Auto follows the background of your terminal. The web page has a \
         switch of its own.",
        Kind::Choice { of: THEMES },
    ),
    field(
        "Terminal",
        "tui.clock",
        "Clock",
        "How the terminal UI writes a time of day.",
        Kind::Choice { of: CLOCKS },
    ),
    field(
        "Terminal",
        "tui.mouse",
        "Mouse",
        "Click and scroll in the terminal UI. Turn it off to select text with the mouse as usual.",
        Kind::Switch,
    ),
    field(
        "Updates",
        "update.look",
        "Look for updates",
        "Look for a newer version at most once a day, after a command. It never installs anything.",
        Kind::Switch,
    ),
    field(
        "New servers",
        "defaults.account",
        "Account",
        "The account that pays when nobody names one.",
        Kind::Account,
    ),
    field(
        "New servers",
        "defaults.hours",
        "Hours",
        "How long a server runs when nobody says. It ends itself after that.",
        Kind::Hours {
            most: crate::MOST_HOURS,
        },
    ),
    field(
        "Caps",
        "caps.day",
        "Dollars a day",
        "The most you spend in any 24 hours, over all accounts and projects. A start that could pass it is refused.",
        Kind::Dollars,
    ),
    field(
        "Caps",
        "caps.month",
        "Dollars a month",
        "The most you spend in a month, over all accounts and projects.",
        Kind::Dollars,
    ),
    field(
        "Caps",
        "caps.hours",
        "Longest hours",
        "The latest end a server may have, in hours from now. A server that needs longer is extended while \
         it runs.",
        Kind::Hours {
            most: crate::MOST_HOURS,
        },
    ),
];
