//! The menu of a narrow window: it opens over the page while it has the keys.

use crossterm::event::{
    KeyCode::{Down, Enter, Left},
    MouseEventKind,
};

use super::{samples, stage::Stage};

const WIDE: (u16, u16) = (120, 40);
const SLIM: (u16, u16) = (80, 24);

#[test]
fn a_slim_menu_shows_its_names_while_it_has_the_keys() {
    let mut stage = Stage::new(samples::full(), SLIM, "servers");
    assert!(!stage.has("Integrations"));
    let page = stage.app.shown.layout.body;
    stage.key(Left);
    for name in ["Work", "Money", "Integrations", "Servers", "Help"] {
        stage.shows(name);
    }
    assert_eq!(stage.app.shown.layout.body, page, "the page does not move");
    stage.key(Down);
    stage.shows("▌Runs");
    stage.key(Enter);
    assert!(!stage.has("Integrations"));
    stage.shows("What ran on the servers");
}

/// `$400.00` behind the menu must not leave a `0.00` beside it.
#[test]
fn an_open_menu_leaves_no_half_of_a_word() {
    let mut stage = Stage::new(samples::full(), SLIM, "overview");
    let beside = |stage: &Stage| -> Vec<String> {
        let text = stage.text();
        let lines = text.lines().skip(1).take(21);
        lines.map(|line| line.chars().skip(25).collect()).collect()
    };
    let open = beside(&stage);
    assert!(open[0].starts_with("Overview  What runs"), "{open:#?}");
    stage.key(Enter);
    for (y, closed) in stage.text().lines().skip(1).take(21).enumerate().skip(1) {
        let cells: Vec<char> = closed.chars().chain(" ".repeat(80).chars()).collect();
        let is_cut = [cells[24], cells[25]]
            .iter()
            .all(|c| c.is_alphanumeric() || *c == '.');
        assert!(
            !is_cut || open[y].is_empty() || open[y].starts_with(' '),
            "{closed}\n{}",
            open[y]
        );
    }
}

#[test]
fn a_slim_window_begins_in_the_menu_unless_a_page_was_asked_for() {
    let begins = |size, page| Stage::new(samples::full(), size, page).app.in_menu;
    assert!(begins(SLIM, "overview"));
    assert!(!begins(SLIM, "servers"));
    assert!(!begins(WIDE, "overview"));
}

#[test]
fn a_click_on_the_slim_menu_goes_straight_to_the_section() {
    let mut stage = Stage::new(samples::full(), SLIM, "servers");
    stage.click("5     │");
    stage.shows("What did I spend");
    assert!(!stage.app.in_menu);
    // No section moves when the menu opens, so a click still finds the one that was seen there.
    let before = stage.find("7     │").1;
    stage.key(Left);
    assert_eq!(stage.find("Accounts").1, before);
    stage.click("Accounts");
    stage.shows("Which accounts can anyrig use?");
    assert!(!stage.app.in_menu);
}

#[test]
fn what_an_open_menu_covers_takes_no_click_and_no_wheel() {
    let mut stage = Stage::new(samples::full(), SLIM, "servers");
    let row = stage.find("loom-bench").1;
    stage.key(Left);
    let before = stage.selected();
    let covered = (0..23).filter(|x| {
        let spot = crate::shell::spots::at(&stage.app, (*x, row));
        spot.is_some_and(|spot| !matches!(spot.on, crate::shell::spots::On::Section(_)))
    });
    assert_eq!(covered.count(), 0);
    stage.mouse(MouseEventKind::ScrollDown, (12, row));
    assert_eq!(stage.selected(), before);
    assert!(stage.app.in_menu);
    // What is beside it is the page, and a click there closes the menu.
    stage.click("loom-bench");
    assert!(!stage.app.in_menu);
    assert_ne!(stage.selected(), before);
    stage.key(Left);
    stage.mouse(
        MouseEventKind::Down(crossterm::event::MouseButton::Left),
        (60, 20),
    );
    assert!(!stage.app.in_menu, "an empty part of the page");
}

/// Beside the box, `$400.00` of the page would stand as `400.00`.
#[test]
fn a_box_leaves_no_half_of_an_amount_beside_it() {
    for width in 80..=120 {
        let mut stage = Stage::new(samples::full(), (width, 24), "settings/limits");
        stage.keys("jjd");
        stage.shows("Remove the cap of $40.00");
        let text = stage.text();
        for (at, _) in text.match_indices("00.00") {
            let before = text[..at].chars().last();
            assert_eq!(before, Some('4'), "{text}");
            assert!(text[..at - 1].ends_with('$'), "{text}");
        }
    }
}
