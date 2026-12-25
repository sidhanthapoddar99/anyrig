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
    /// A whole number of minutes.
    Minutes {
        least: u32,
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
    /// The page of the settings it stands on, by its ID in the page list, and the heading there.
    pub page: &'static str,
    pub group: &'static str,
    #[serde(flatten)]
    pub kind: Kind,
}

const fn field(
    (page, group): (&'static str, &'static str),
    key: &'static str,
    title: &'static str,
    what: &'static str,
    kind: Kind,
) -> Field {
    Field {
        key,
        title,
        what,
        page,
        group,
        kind,
    }
}

const TERMINAL: (&str, &str) = ("general", "Terminal");
const UPDATES: (&str, &str) = ("general", "Updates");
const WATCHING: (&str, &str) = ("general", "Watching");
const NEW_SERVERS: (&str, &str) = ("limits", "New servers");
const CAPS: (&str, &str) = ("limits", "Caps");

/// In the order a screen shows them.
pub const FIELDS: &[Field] = &[
    field(
        TERMINAL,
        "tui.theme",
        "Colours",
        "The colours of the terminal UI. Auto follows the background of your terminal. The web page has a \
         switch of its own.",
        Kind::Choice { of: THEMES },
    ),
    field(
        TERMINAL,
        "tui.clock",
        "Clock",
        "How the terminal UI writes a time of day.",
        Kind::Choice { of: CLOCKS },
    ),
    field(
        TERMINAL,
        "tui.mouse",
        "Mouse",
        "Click and scroll in the terminal UI. Turn it off to select text with the mouse as usual.",
        Kind::Switch,
    ),
    field(
        UPDATES,
        "update.look",
        "Look for updates",
        "Look for a newer version at most once a day, after a command. It never installs anything.",
        Kind::Switch,
    ),
    field(
        WATCHING,
        "usage.watch",
        "Watch the servers",
        "See how busy each open server is, every few minutes while the background service watches it, and once a \
         minute at the server of a command. It never ends one, and never keeps one awake.",
        Kind::Switch,
    ),
    field(
        WATCHING,
        "usage.idle_minutes",
        "Idle after",
        "How many minutes a server has to do nothing until anyrig points it out. The label idle-ok=yes keeps \
         one server quiet.",
        Kind::Minutes {
            least: crate::LEAST_IDLE,
            most: crate::MOST_IDLE,
        },
    ),
    field(
        UPDATES,
        "catalog.refresh",
        "Keep prices new",
        "Read the prices of your accounts again when they are old, at most once an hour, while the background \
         service or the web page runs. It asks the providers and starts nothing.",
        Kind::Switch,
    ),
    field(
        NEW_SERVERS,
        "defaults.account",
        "Account",
        "The account that pays when nobody names one.",
        Kind::Account,
    ),
    field(
        NEW_SERVERS,
        "defaults.hours",
        "Hours",
        "How long a server runs when nobody says. It ends itself after that.",
        Kind::Hours {
            most: crate::MOST_HOURS,
        },
    ),
    field(
        CAPS,
        "caps.day",
        "Dollars a day",
        "The most you spend in any 24 hours, over all accounts and projects. A start that could pass it is refused.",
        Kind::Dollars,
    ),
    field(
        CAPS,
        "caps.month",
        "Dollars a month",
        "The most you spend in a month, over all accounts and projects.",
        Kind::Dollars,
    ),
    field(
        CAPS,
        "caps.hours",
        "Longest hours",
        "The latest end a server may have, in hours from now. A server that needs longer is extended while \
         it runs.",
        Kind::Hours {
            most: crate::MOST_HOURS,
        },
    ),
];
