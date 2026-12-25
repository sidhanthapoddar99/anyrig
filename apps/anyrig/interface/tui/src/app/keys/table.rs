//! The entries of the table of keys.

use std::sync::LazyLock;

use anyrig_pages::SECTIONS;
use crossterm::event::KeyCode::{
    self, BackTab, Backspace, Char, Down, End, Enter, Esc, Home, Left, PageDown, PageUp, Right,
    Tab, Up,
};

use super::{
    Act, App, By, Key,
    Place::{self, Choice, Field, Input, Lookup, Menu, Notice, Page, Question, Search, Small},
};
use crate::app::{edit::Dialog, work::boxes::Ending};

const BOTH: &[Place] = &[Menu, Page];

const YES: &[(KeyCode, Act)] = &[(Char('y'), Act::Keep), (Char('Y'), Act::Keep)];

fn key(
    places: &'static [Place],
    name: &str,
    short: &'static str,
    long: &'static str,
    binds: &[(KeyCode, Act)],
) -> Key {
    Key {
        places,
        name: name.to_owned(),
        short,
        long,
        binds: binds.to_vec(),
        works: |_| true,
    }
}

/// The most useful first, because a narrow footer shows only the first ones.
pub(super) static TABLE: LazyLock<Vec<Key>> = LazyLock::new(|| {
    let sections: Vec<_> = SECTIONS
        .iter()
        .enumerate()
        .map(|(at, section)| (Char(section.key), Act::Section(at)))
        .filter(|(key, _)| *key != Char('?'))
        .collect();
    let help = SECTIONS.iter().position(|section| section.key == '?');
    vec![
        // In the menu.
        key(
            &[Menu],
            "↑↓",
            "sections",
            "go through the sections, also j and k",
            &[
                (Down, Act::Menu(1)),
                (Up, Act::Menu(-1)),
                (Char('j'), Act::Menu(1)),
                (Char('k'), Act::Menu(-1)),
            ],
        ),
        key(
            &[Menu],
            "Enter",
            "into the page",
            "go into the page, also →",
            &[(Enter, Act::IntoPage), (Right, Act::IntoPage)],
        ),
        // On a page.
        key(
            &[Page],
            "Enter",
            "open",
            "open the selected row, also →",
            &[(Enter, Act::Open), (Right, Act::Open)],
        )
        .when(App::can_open),
        key(
            &[Page],
            "Enter",
            "change",
            "change the selected setting, also Space",
            &[(Enter, Act::Change), (Char(' '), Act::Change)],
        )
        .when(App::can_change),
        key(
            &[Page],
            "Enter",
            "change",
            "change the selected field of a new server",
            &[(Enter, Act::Fill)],
        )
        .when(App::can_fill),
        key(
            &[Page],
            "Enter",
            "start it",
            "show the whole start once more, and ask",
            &[(Enter, Act::Fill)],
        )
        .when(App::can_start),
        key(
            &[Page],
            "c",
            "stop it",
            "stop a start, and end what it started",
            &[(Char('c'), Act::Stop)],
        )
        .when(App::can_stop),
        key(
            &[Page],
            "d",
            "take away",
            "take something that is done off the list",
            &[(Char('d'), Act::Forget)],
        )
        .when(App::can_forget),
        key(
            &[Page],
            "e",
            "longer",
            "let the selected server run longer",
            &[(Char('e'), Act::Longer)],
        )
        .when(App::can_run_longer),
        key(
            &[Page],
            "x",
            "end",
            "end the selected server or group, or those that you picked",
            &[(Char('x'), Act::End)],
        )
        .when(App::can_end),
        key(
            &[Page],
            "e",
            "keep longer",
            "keep the selected bucket, snapshot or image longer",
            &[(Char('e'), Act::Longer)],
        )
        .when(App::can_keep),
        key(
            &[Page],
            "x",
            "delete",
            "delete the selected bucket, snapshot or image",
            &[(Char('x'), Act::End)],
        )
        .when(App::can_keep),
        key(
            &[Page],
            "Space",
            "pick",
            "pick servers one by one, to end them together",
            &[(Char(' '), Act::Mark)],
        )
        .when(App::can_pick),
        key(
            &[Page],
            "←→",
            "other value",
            "change a switch or a choice at once",
            &[(Right, Act::Step(1)), (Left, Act::Step(-1))],
        )
        .when(App::can_step),
        key(
            &[Page],
            "d",
            "default",
            "put the selected setting back to its default",
            &[(Char('d'), Act::Default)],
        )
        .when(App::can_default),
        key(
            &[Page],
            "↑↓",
            "move",
            "select a row or scroll, also j and k",
            &[
                (Down, Act::Move(By::Rows(1))),
                (Up, Act::Move(By::Rows(-1))),
                (Char('j'), Act::Move(By::Rows(1))),
                (Char('k'), Act::Move(By::Rows(-1))),
            ],
        )
        .when(App::can_move),
        key(
            BOTH,
            "Tab",
            "next page",
            "the next page of the section, and Shift+Tab the one before",
            &[(Tab, Act::Tab(1)), (BackTab, Act::Tab(-1))],
        )
        .when(App::has_tabs),
        key(
            &[Page],
            "/",
            "find",
            "find rows that hold every word you type",
            &[(Char('/'), Act::Find)],
        )
        .when(App::can_find),
        key(
            &[Page],
            "s",
            "sort",
            "sort by the next column",
            &[(Char('s'), Act::Sort)],
        )
        .when(App::can_find),
        key(
            &[Page],
            "Esc",
            "back",
            "one step back: the search, the opened row, the page",
            &[(Esc, Act::Back)],
        ),
        key(
            &[Page],
            "S",
            "turn",
            "turn the order round",
            &[(Char('S'), Act::Turn)],
        )
        .when(App::is_sorted),
        key(
            &[Page],
            "←",
            "menu",
            "back to the menu, or out of an opened row",
            &[(Left, Act::IntoMenu)],
        )
        .when(|app| !app.can_step()),
        key(
            &[Page],
            "PgUp PgDn",
            "a screen",
            "move by a screen, and Home and End to the ends",
            &[
                (PageDown, Act::Move(By::Pages(1))),
                (PageUp, Act::Move(By::Pages(-1))),
                (Home, Act::Move(By::First)),
                (End, Act::Move(By::Last)),
            ],
        )
        .when(App::can_move),
        Key {
            binds: sections,
            ..key(
                BOTH,
                "0-9 H",
                "section",
                "open the section with that key in the menu",
                &[],
            )
        },
        key(
            BOTH,
            "r",
            "read again",
            "read everything again now",
            &[(Char('r'), Act::Read)],
        ),
        // In a search.
        key(
            &[Search],
            "Enter",
            "keep it",
            "keep the search and go to the rows",
            &[(Enter, Act::Keep)],
        ),
        key(
            &[Search],
            "Esc",
            "clear it",
            "end the search",
            &[(Esc, Act::Leave)],
        ),
        key(
            &[Search],
            "↑↓",
            "move",
            "",
            &[
                (Down, Act::Move(By::Rows(1))),
                (Up, Act::Move(By::Rows(-1))),
            ],
        )
        .when(App::can_move),
        // In a field of the form.
        key(
            &[Field],
            "Enter",
            "keep it",
            "keep it and go to the next field, also Tab and ↓",
            &[
                (Enter, Act::Next(1)),
                (Tab, Act::Next(1)),
                (Down, Act::Next(1)),
            ],
        ),
        key(
            &[Field],
            "↑",
            "the one above",
            "keep it and go to the field above, also Shift+Tab",
            &[(Up, Act::Next(-1)), (BackTab, Act::Next(-1))],
        ),
        key(
            &[Field],
            "Esc",
            "undo",
            "put back what stood there",
            &[(Esc, Act::Leave)],
        ),
        // In a dialog.
        key(&[Input], "Enter", "save", "", &[(Enter, Act::Keep)])
            .when(|app| matches!(app.dialog, Some(Dialog::Edit(_)))),
        key(&[Input], "Enter", "go on", "", &[(Enter, Act::Keep)])
            .when(|app| matches!(&app.dialog, Some(Dialog::Longer(it)) if it.ready().is_some())),
        key(&[Input], "Enter", "end now", "", &[(Enter, Act::Keep)])
            .when(|app| matches!(&app.dialog, Some(Dialog::Ending(it)) if Ending::is_meant(it))),
        key(&[Input], "Enter", "delete now", "", &[(Enter, Act::Keep)]).when(
            |app| matches!(&app.dialog, Some(Dialog::Kept(it)) if it.deletes && it.is_ready()),
        ),
        key(&[Input], "Enter", "go on", "", &[(Enter, Act::Keep)]).when(
            |app| matches!(&app.dialog, Some(Dialog::Kept(it)) if !it.deletes && it.is_ready()),
        ),
        key(&[Input], "Esc", "leave it", "", &[(Esc, Act::Leave)]),
        key(
            &[Choice, Lookup],
            "Enter",
            "choose",
            "",
            &[(Enter, Act::Keep)],
        ),
        key(
            &[Lookup],
            "↑↓",
            "go through the list",
            "",
            &[(Down, Act::Pick(1)), (Up, Act::Pick(-1))],
        ),
        key(
            &[Choice],
            "↑↓",
            "other value",
            "",
            &[
                (Down, Act::Pick(1)),
                (Up, Act::Pick(-1)),
                (Char('j'), Act::Pick(1)),
                (Char('k'), Act::Pick(-1)),
            ],
        ),
        key(
            &[Choice, Lookup],
            "Esc",
            "leave it",
            "",
            &[(Esc, Act::Leave)],
        ),
        key(
            &[Question],
            // Not Enter, because that sent the amount, and a second press would come through by accident.
            "y",
            "yes, change it",
            "",
            YES,
        )
        .when(|app| matches!(app.dialog, Some(Dialog::Edit(_)))),
        key(&[Question], "y", "yes, start it", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Sure(_)))),
        key(&[Question], "y", "yes, let it run longer", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Longer(_)))),
        key(&[Question], "y", "yes, keep it longer", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Kept(_)))),
        key(&[Question], "y", "yes, stop it", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Stop { .. }))),
        key(&[Question], "y", "yes, leave", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Leave))),
        key(&[Question], "y", "yes, ask them", "", YES)
            .when(|app| matches!(app.dialog, Some(Dialog::Pay(_)))),
        key(&[Question], "Esc", "no", "", &[(Esc, Act::Leave)]),
        key(
            &[Notice],
            "Enter",
            "close",
            "",
            &[(Enter, Act::Leave), (Esc, Act::Leave)],
        ),
        key(
            &[Input, Search, Field, Lookup],
            "Backspace",
            "",
            "",
            &[(Backspace, Act::Erase)],
        ),
        // Always at the end of the footer.
        key(
            BOTH,
            "?",
            "help",
            "open this page, and go back from it",
            &help
                .map(|at| vec![(Char('?'), Act::Section(at))])
                .unwrap_or_default(),
        ),
        key(
            &[Menu, Page, Small],
            "q",
            "quit",
            "quit, also Ctrl+C from anywhere. Ctrl+Z pauses",
            &[(Char('q'), Act::Quit)],
        ),
    ]
});
