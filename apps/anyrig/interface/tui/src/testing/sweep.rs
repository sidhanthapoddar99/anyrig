//! Every page in every window, colour and theme, with little, much and wrong data.

use anyrig_inventory::view::Snapshot;
use crossterm::event::KeyCode::{Down, End, Enter, PageDown};
use serde_json::json;

use super::{
    samples,
    stage::{Stage, addresses},
};
use crate::theme::{Depth, Ground};

const SIZES: [(u16, u16); 6] = [
    (80, 22),
    (80, 24),
    (100, 30),
    (120, 40),
    (160, 48),
    (200, 60),
];

fn homes() -> Vec<(&'static str, Option<Snapshot>)> {
    vec![
        ("nothing read", None),
        ("empty", Some(samples::empty())),
        ("full", Some(samples::full())),
        ("wrong file", Some(samples::wrong_file())),
        ("long names", Some(samples::long_names())),
    ]
}

/// Every line of the page is as wide as its place, and nothing else would be cut or left open.
fn fits(stage: &Stage, what: &str) {
    let shown = &stage.app.shown;
    let layout = shown.layout;
    let side = layout.side.map_or(0, |side| side.width);
    for (sheet, width) in [
        (&shown.main, layout.body.width),
        (&shown.side, side),
        (&shown.foot, layout.foot.width),
    ] {
        for line in &sheet.lines {
            let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            assert_eq!(line.width(), usize::from(width), "{what}: {text}");
            assert!(!text.chars().any(char::is_control), "{what}: {text:?}");
        }
    }
    let text = stage.text();
    let row = |at: usize| text.lines().nth(at).unwrap_or_default().to_owned();
    // The edges of the menu stand on every row, so nothing was drawn over them.
    let last = usize::from(layout.menu.bottom()) - 1;
    for y in usize::from(layout.menu.y) + 1..last {
        assert!(row(y).starts_with('│'), "{what}\n{text}");
    }
    let keys = row(usize::from(layout.keys.y));
    assert!(
        keys.contains("? help") && keys.contains("q quit"),
        "{what}\n{text}"
    );
}

#[test]
fn nothing_overflows_on_any_page_in_any_window() {
    for (name, home) in homes() {
        for size in SIZES {
            for page in addresses() {
                let what = format!("{page} at {size:?} with {name}");
                let colors = (Depth::Full, None);
                let mut stage = Stage::with(home.clone(), size, &page, colors);
                fits(&stage, &what);
                for key in [Down, PageDown, End, Enter] {
                    stage.key(key);
                    if stage.app.dialog.is_none() {
                        fits(&stage, &format!("{what} after {key:?}"));
                    }
                }
            }
        }
    }
}

#[test]
fn every_theme_and_depth_draws_the_same_words() {
    let depths = [Depth::Full, Depth::Cube, Depth::Sixteen, Depth::Nothing];
    for page in addresses() {
        let first = Stage::new(samples::full(), (120, 40), &page).text();
        for depth in depths {
            for theme in ["dark", "light", "auto"] {
                for ground in [None, Some(Ground::Light)] {
                    let mut home = samples::full();
                    home.settings = samples::settings(&[("tui.theme", json!(theme), 2)]);
                    let same = Stage::with(Some(home), (120, 40), &page, (depth, ground));
                    same.buffer();
                    if !page.starts_with("settings") {
                        assert_eq!(same.text(), first, "{page} in {theme} with {depth:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_window_that_is_too_small_says_so_in_one_sentence() {
    for size in [(79, 40), (120, 21), (20, 5), (1, 1)] {
        let mut stage = Stage::new(samples::full(), size, "overview");
        stage.text();
        if size.0 >= 79 {
            stage.shows("anyrig needs a window of 80 by 22 or more");
        }
        // No key may change what the person cannot see.
        stage.key(Down);
        assert_eq!(stage.keys("0d"), []);
    }
}

/// The window can shrink between the message about its size and the next picture.
#[test]
fn a_window_smaller_than_the_last_known_size_is_no_harm() {
    let mut stage = Stage::new(samples::full(), (120, 40), "servers");
    stage.app.mouse_at = Some((119, 39));
    for (width, height) in [(80, 22), (30, 9), (1, 1), (0, 0)] {
        let area = ratatui::layout::Rect::new(0, 0, width, height);
        crate::shell::draw(&stage.app, &mut ratatui::buffer::Buffer::empty(area));
    }
}
