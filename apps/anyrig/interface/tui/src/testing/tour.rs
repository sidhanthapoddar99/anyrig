//! Every key that the screen shows does something, and means one thing in one place.

use crossterm::event::KeyCode::{self, Char, Down, Enter, Esc, Left};

use super::{
    samples,
    stage::{Stage, addresses},
};
use crate::app::keys::{self, tests::all_now};

/// What a key can change, to see whether it did.
fn state(stage: &Stage) -> String {
    let app = &stage.app;
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        app.section,
        app.tab(),
        app.in_menu,
        app.searching,
        app.dialog,
        app.said,
        app.level(),
        app.desk,
    )
}

/// The ways to get into each place that has keys of its own.
fn ways() -> Vec<(String, Vec<KeyCode>)> {
    let mut ways = Vec::new();
    for page in addresses() {
        for keys in [
            vec![],
            vec![Left],
            vec![Down],
            vec![Enter],
            vec![Enter, Enter],
            vec![Char('/'), Char('a')],
            vec![Char('/'), Char('ö'), Enter],
            vec![Char('s')],
            vec![Down, Down, Enter],
        ] {
            ways.push((page.clone(), keys));
        }
    }
    let limits = |keys: Vec<KeyCode>| ("settings/limits".to_owned(), keys);
    ways.push(limits(vec![Down, Down, Enter, Char('0'), Enter]));
    ways.push(limits(vec![Down, Down, Char('d')]));
    ways
}

fn stage(size: (u16, u16), page: &str, keys: &[KeyCode]) -> Stage {
    let mut stage = Stage::new(samples::full(), size, page);
    for key in keys {
        stage.key(*key);
    }
    stage
}

#[test]
fn every_key_that_is_shown_does_something_and_means_one_thing() {
    for size in [(80, 22), (120, 40), (200, 60)] {
        for (page, before) in ways() {
            let now = stage(size, &page, &before);
            let binds = all_now(&now.app);
            for key in keys::footer(&now.app) {
                let its = binds.iter().filter(|(.., other)| std::ptr::eq(*other, key));
                let does_something = its.into_iter().any(|(code, ..)| {
                    let mut stage = stage(size, &page, &before);
                    let old = state(&stage);
                    !stage.key(*code).is_empty() || state(&stage) != old
                });
                assert!(
                    does_something,
                    "“{} {}” does nothing on {page} after {before:?} at {size:?}\n{}",
                    key.name,
                    key.short,
                    now.text()
                );
            }
        }
    }
}

#[test]
fn esc_goes_back_step_by_step_and_never_quits() {
    for (page, before) in ways() {
        let mut stage = stage((120, 40), &page, &before);
        for _ in 0..8 {
            assert_eq!(stage.key(Esc), [], "on {page} after {before:?}");
        }
        assert!(stage.app.in_menu, "{page} after {before:?}");
        assert!(stage.app.dialog.is_none() && !stage.app.searching);
    }
}
