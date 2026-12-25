//! The one table of keys. The reader, the footer and the help all use it, so a key that the screen shows
//! always works, and it has one meaning in one place.

mod table;

use crossterm::event::{
    KeyCode::{self, Char},
    KeyEvent, KeyModifiers,
};

use self::{
    Place::{Field, Input, Lookup, Menu, Page, Search},
    table::TABLE,
};
use super::App;

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Quit,
    /// Gives the terminal to the shell until the person comes back.
    Pause,
    Section(usize),
    /// To the next page of the section, or the one before.
    Tab(isize),
    /// Up and down in the menu.
    Menu(isize),
    IntoPage,
    IntoMenu,
    Move(By),
    /// Opens the selected row.
    Open,
    /// One step back.
    Back,
    Find,
    /// The next column to sort by, or the other way round.
    Sort,
    Turn,
    Read,
    /// Changes the selected setting: a dialog, or at once.
    Change,
    /// The next word of a choice, or the one before.
    Step(isize),
    /// Opens the selected field of the form, or its last question.
    Fill,
    /// Picks a server to end it together with others, or puts it back.
    Mark,
    /// Lets a server run longer.
    Longer,
    End,
    /// Stops a start.
    Stop,
    /// Takes a finished job off the screen.
    Forget,
    /// Keeps what was typed into the form and goes on to another row.
    Next(isize),
    Default,
    /// In a search or a dialog.
    Keep,
    Leave,
    Erase,
    EraseAll,
    Pick(isize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    Rows(isize),
    Pages(isize),
    First,
    Last,
}

/// Which part of the screen has the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// The window is too small to show what a key would do.
    Small,
    Menu,
    Page,
    /// Letters go into the search.
    Search,
    /// Letters go into a row of the form.
    Field,
    /// Letters go into the dialog.
    Input,
    /// Letters look for a word of its list.
    Lookup,
    Choice,
    Question,
    /// It only says something.
    Notice,
    /// A change is being saved.
    Saving,
}

pub(crate) struct Key {
    places: &'static [Place],
    /// What the footer and the help call it.
    pub(crate) name: String,
    /// One or two words for the footer.
    pub(crate) short: &'static str,
    /// A sentence for the help. Empty where the footer says it all.
    long: &'static str,
    binds: Vec<(KeyCode, Act)>,
    /// Whether it does something now.
    works: fn(&App) -> bool,
}

impl Key {
    pub(super) fn when(mut self, works: fn(&App) -> bool) -> Self {
        self.works = works;
        self
    }

    /// What it does first, for a click on it.
    pub(crate) fn act(&self) -> Option<Act> {
        self.binds.first().map(|(_, act)| *act)
    }
}

/// What the key does in this place now, and nothing when it means nothing there.
pub(crate) fn read(app: &App, event: KeyEvent) -> Option<Act> {
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        return match event.code {
            Char('c') => Some(Act::Quit),
            Char('z') => Some(Act::Pause),
            Char('u') if matches!(app.place(), Input | Search | Field | Lookup) => {
                Some(Act::EraseAll)
            }
            _ => None,
        };
    }
    if event.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    working(app)
        .flat_map(|key| &key.binds)
        .find(|(code, _)| *code == event.code)
        .map(|(_, act)| *act)
}

/// The entries of the table that do something now.
fn working(app: &App) -> impl Iterator<Item = &'static Key> {
    let place = app.place();
    TABLE
        .iter()
        .filter(move |key| key.places.contains(&place) && (key.works)(app))
}

/// What the footer shows, the most useful first. The last ones always stay.
pub(crate) fn footer(app: &App) -> Vec<&'static Key> {
    working(app).filter(|key| !key.short.is_empty()).collect()
}

/// Whether the footer must keep it when there is little room.
pub(crate) fn stays(key: &Key) -> bool {
    matches!(key.name.as_str(), "?" | "q")
}

/// The keys by the place they work in, for the help.
pub(crate) fn help() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let of = |wanted: fn(&Key) -> bool| {
        TABLE
            .iter()
            .filter(|key| !key.long.is_empty() && wanted(key))
            .map(|key| (key.name.as_str(), key.long))
            .collect()
    };
    vec![
        (
            "Keys everywhere",
            of(|key| key.places.contains(&Menu) && key.places.contains(&Page)),
        ),
        ("Keys in the menu", of(|key| key.places == [Menu])),
        ("Keys on a page", of(|key| key.places == [Page])),
        ("Keys in a search", of(|key| key.places == [Search])),
        ("Keys in a field", of(|key| key.places == [Field])),
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Every key that works now, with the entry it stands in. Two entries for one key are an error.
    pub(crate) fn all_now(app: &App) -> Vec<(KeyCode, Act, &'static Key)> {
        let mut out: Vec<(KeyCode, Act, &'static Key)> = Vec::new();
        for key in working(app) {
            for (code, act) in &key.binds {
                if let Some((_, _, other)) = out.iter().find(|(seen, ..)| seen == code) {
                    panic!("{code:?} means “{}” and “{}”", other.short, key.short);
                }
                out.push((*code, *act, key));
            }
        }
        out
    }
}
