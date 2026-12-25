//! Several servers at once: how they are asked for, how they stand together, and how they end.

use anyrig_actions::jobs::State;
use crossterm::event::KeyCode::{Down, End, Enter, Esc, Home};

use super::bench::Bench;

const SIZE: (u16, u16) = (120, 40);

/// Fills in the form, with this in the fields for how many and for how many at least.
fn filled(size: (u16, u16), many: &str, at_least: &str) -> Bench {
    let mut bench = Bench::new(size, "servers/start");
    bench.fill("nightly");
    bench.key(Home);
    for _ in 0..4 {
        bench.key(Down);
    }
    // Enter ends one field and stands on the next one then.
    for text in [many, at_least] {
        bench.key(Enter);
        bench.keys(text);
        bench.key(Enter);
    }
    bench.key(End);
    bench
}

#[test]
fn several_are_started_for_one_price_and_stand_and_end_together() {
    let mut bench = filled(SIZE, "3", "");
    for words in ["How many          3", "$2.16", "$7.84 of $10.00"] {
        bench.stage.shows(words);
    }
    bench.key(Enter);
    bench.stage.shows("Start");
    bench.keys("y");
    let job = bench.done();
    assert_eq!((job.state, job.servers.len()), (State::Done, 3), "{job:?}");
    assert_eq!((bench.orders(), bench.fake.starts()), (1, 3));

    bench.key(Esc);
    let page = bench.stage.find("Groups");
    bench
        .stage
        .app
        .take(crate::app::msg::Msg::Mouse(click(page)));
    for words in ["nightly", "3 of 3", "$1.08/h"] {
        bench.stage.shows(words);
    }
    bench.key(Enter);
    for words in [
        "3 open, and 3 were asked for",
        "nightly-1",
        "nightly-3",
        "group=nightly",
    ] {
        bench.stage.shows(words);
    }
    // No key alone ends them, and neither does the name of one.
    bench.keys("x");
    bench.stage.shows("End 3 servers");
    bench.keys("1");
    bench.key(Enter);
    assert_eq!(bench.orders(), 1);
    bench.key(crossterm::event::KeyCode::Backspace);
    bench.keys("3");
    bench.key(Enter);
    let job = bench.done();
    assert_eq!((job.state, job.servers.len()), (State::Done, 3), "{job:?}");
    assert_eq!(bench.fake.left(), []);
    bench.key(Esc);
    bench.stage.shows("This is no longer there");
    bench.key(Esc);
    bench.stage.shows("No open servers belong together.");
}

fn click((column, row): (u16, u16)) -> crossterm::event::MouseEvent {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// The day's cap has room for thirteen of them.
#[test]
fn too_many_are_refused_at_their_field_unless_fewer_will_do() {
    let mut bench = filled(SIZE, "14", "");
    bench.stage.shows("refused, see why");
    bench.key(Enter);
    assert!(bench.stage.app.dialog.is_none());

    let mut bench = filled(SIZE, "14", "2");
    bench.stage.shows("Enter shows it once more");
    bench.key(Enter);
    bench.stage.shows("13");
    assert_eq!((bench.orders(), bench.fake.starts()), (0, 0));

    let bench = filled(SIZE, "2", "3");
    bench.stage.shows("refused, see why");
    let bench = filled(SIZE, "two", "");
    bench.stage.shows("refused, see why");
}

/// The smallest window that a terminal opens with still shows the price for all, and what is left of the caps.
#[test]
fn the_whole_price_is_in_sight_in_a_small_window() {
    for size in [(80, 22), (80, 24)] {
        let bench = filled(size, "3", "1");
        for words in ["Start it", "Most it can cost", "$2.16", "$7.84 of $10.00"] {
            bench.stage.shows(words);
        }
    }
}

/// One of a group can end alone, and the others stay.
#[test]
fn one_of_a_group_is_opened_from_it_and_ends_alone() {
    let mut bench = filled(SIZE, "2", "");
    bench.key(Enter);
    bench.keys("y");
    bench.done();
    bench.key(Esc);
    let page = bench.stage.find("Groups");
    bench
        .stage
        .app
        .take(crate::app::msg::Msg::Mouse(click(page)));
    bench.key(Enter);
    bench.key(Enter);
    bench.stage.shows("Its commands");
    bench.keys("x");
    bench.stage.shows("End this server");
    bench.key(Esc);
    let first = bench.inventory.read().expect("read").groups[0].servers[0].clone();
    let name = |bench: &Bench| {
        let servers = bench.inventory.read().expect("read").servers;
        let one = servers
            .into_iter()
            .find(|one| Some(one.id.as_str()) == item(bench));
        one.expect("the server that is open").name
    };
    let its = name(&bench);
    assert!(its.starts_with("nightly-"), "{its} and {first}");
    bench.keys("x");
    bench.keys(&its);
    bench.key(Enter);
    let job = bench.done();
    assert_eq!((job.state, job.servers.len()), (State::Done, 1), "{job:?}");
    assert_eq!(bench.fake.left().len(), 1);
    for _ in 0..3 {
        bench.key(Esc);
    }
    bench.stage.shows("1 of 2");
}

fn item(bench: &Bench) -> Option<&str> {
    bench.stage.app.level()?.item.as_deref()
}
