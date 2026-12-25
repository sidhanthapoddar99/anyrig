//! A person starts, extends and ends servers with the keys and the mouse, on the fake provider.

use anyrig_actions::jobs::State;
use anyrig_fake::{Operation, Trouble};
use anyrig_types::words::Times;
use crossterm::event::{
    KeyCode::{Backspace, Down, End, Enter, Esc, Home, Left, Right, Up},
    KeyEvent, KeyModifiers,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

use super::bench::Bench;
use crate::app::{edit::Dialog, msg::Msg, work::Ask};

const SIZE: (u16, u16) = (120, 40);

fn at(page: &str) -> Bench {
    Bench::new(SIZE, page)
}

/// This much time after the start of the fake's day, as the engine says it in this computer's own zone.
fn time(minutes: i64) -> String {
    let now = "2026-01-01T00:00:00Z".parse::<Timestamp>().expect("a time");
    let times = Times {
        zone: TimeZone::system(),
        twelve_hours: false,
    };
    times.when(now + SignedDuration::from_mins(minutes), now)
}

#[test]
fn a_start_shows_its_price_first_asks_once_and_says_how_to_reach_the_server() {
    let mut bench = at("servers/start");
    bench.stage.shows("choose a type first");
    bench.fill("demo");
    for words in [
        "$0.36/h",
        &time(120),
        "$0.72",
        "Left after it",
        "$9.28 of $10.00, last 24 hours, all accounts",
        "$99.28 of $100.00, this month, all accounts",
        "Enter shows it once more",
    ] {
        bench.stage.shows(words);
    }
    bench.key(Enter);
    bench.stage.shows("Start this server?");
    bench.stage.shows("nowhere-1 at fake");
    bench.stage.shows("y yes, start it");
    assert_eq!(bench.orders(), 0);
    bench.keys("y");
    assert_eq!(bench.orders(), 1);
    let job = bench.done();
    assert_eq!(job.state, State::Done, "{job:?}");
    let id = job.servers[0].to_string();
    for words in [
        "demo was started",
        "✓ Ask the provider for the server",
        "✓ Let the server prove that it ends by itself",
        "It proved that it ends by itself: ",
        &time(120),
        &format!("anyrig ssh {id}"),
        &format!("anyrig down {id}"),
    ] {
        bench.stage.shows(words);
    }
    // Back on the form, the next server needs a name of its own, and nothing is asked twice.
    bench.key(Esc);
    bench.stage.shows("made up from the type");
    bench.stage.shows("t3.small");
    bench.stage.shows("✓ done");
    assert_eq!(bench.fake.starts(), 1);
}

/// Enter is held down over the whole form, and then somebody clicks and clicks.
#[test]
fn no_held_key_and_no_double_click_starts_anything_or_does_it_twice() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    for _ in 0..40 {
        bench.key(Enter);
    }
    assert_eq!((bench.orders(), bench.fake.starts()), (0, 0));
    assert!(matches!(bench.stage.app.dialog, Some(Dialog::Sure(_))));
    bench.key(Esc);

    // The row is selected, so a click on it opens the question.
    bench.click("Start it");
    bench.stage.shows("Start this server?");
    bench.key(Esc);
    bench.click("Enter start it");
    bench.stage.shows("Start this server?");
    let at = bench.stage.find("y yes, start it");
    bench.key(Esc);
    let is_there = bench.stage.find("Enter start it") == at;
    assert!(is_there, "a double click would lie on the answer");
    bench.click("Enter start it");
    for _ in 0..5 {
        bench.click("y yes, start it");
    }
    assert_eq!((bench.orders(), bench.fake.starts()), (0, 0));

    // Another click somewhere else on it does answer, once.
    let effects = bench.stage.mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        (at.0 + 6, at.1),
    );
    bench.act(effects);
    for _ in 0..10 {
        bench.keys("y");
        bench.key(Enter);
    }
    bench.done();
    assert_eq!((bench.orders(), bench.fake.starts()), (1, 1));
}

#[test]
fn a_refusal_stands_under_its_field_and_nothing_else_moves() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    let place = |bench: &Bench, words: &str| bench.stage.find(words).1;
    let (price, button) = (place(&bench, "Most it can cost"), place(&bench, "Start it"));
    bench.key(Home);
    bench.key(Down);
    bench.down_to_the_time();
    bench.key(Enter);
    bench.keys("x");
    bench.stage.shows("Time              2hx▏");
    let text = bench.stage.text();
    let mut lines = text.lines().skip_while(|line| !line.contains("2hx"));
    let below = lines.nth(1).unwrap_or_default();
    assert!(
        below.contains("▲") && below.contains("“2hx” cannot be understood"),
        "{text}"
    );
    bench.stage.shows("Write it");
    bench.stage.shows("refused, see why");
    assert_eq!(place(&bench, "Most it can cost"), price);
    // What was typed is put back, and the price comes back with it.
    bench.key(Esc);
    bench.stage.shows("Enter shows it once more");
    assert_eq!(
        (place(&bench, "Most it can cost"), place(&bench, "Start it")),
        (price, button)
    );

    // Past the cap the time has to change.
    bench.key(Enter);
    bench.key(Backspace);
    bench.key(Backspace);
    bench.keys("30h");
    bench.stage.shows("Time              30h▏");
    let text = bench.stage.text();
    let mut lines = text.lines().skip_while(|line| !line.contains("30h▏"));
    assert!(
        lines.nth(1).is_some_and(|line| line.contains("▲")),
        "{text}"
    );
    assert_eq!(place(&bench, "Most it can cost"), price);
}

#[test]
fn a_price_that_rose_after_the_person_saw_it_is_refused_and_the_new_one_stands_there() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    bench.key(Enter);
    bench.fake.raise_price();
    bench.keys("y");
    let job = bench.done();
    assert_eq!(job.state, State::Failed);
    bench
        .stage
        .shows("The price rose since you saw it. It could cost $1.44 now");
    bench.stage.shows("Nothing was started.");
    assert_eq!(bench.fake.starts(), 0);
}

#[test]
fn a_start_can_be_stopped_and_says_that_nothing_is_left() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    bench.fake.make_trouble(Operation::Start, Trouble::Silent);
    bench.key(Enter);
    bench.keys("y");
    let began = std::time::Instant::now();
    while bench.fake.starts() == 0 {
        assert!(began.elapsed() < std::time::Duration::from_secs(20));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    bench.look();
    bench.stage.shows("◐ at work");
    bench.keys("c");
    bench.stage.shows("Stop this start?");
    bench.keys("y");
    let job = bench.done();
    assert_eq!(job.state, State::Stopped, "{job:?}");
    bench
        .stage
        .shows("The provider says that the server is gone again.");
    assert_eq!(bench.fake.left(), []);
}

#[test]
fn a_failure_that_may_still_cost_money_says_so_on_every_page_until_it_was_read() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    bench.fake.make_trouble(Operation::Start, Trouble::NoTimer);
    bench.fake.make_trouble(Operation::End, Trouble::Offline);
    bench.key(Enter);
    bench.keys("y");
    bench.key(Esc);
    bench.keys("5");
    let job = bench.done();
    assert_eq!(job.state, State::Failed, "{job:?}");
    let left = &job.failure.as_ref().expect("a failure").left;
    assert_eq!(left.may_run.len(), 1);
    bench
        .stage
        .shows("▲ Starting demo failed, and it may still cost money. Press 2");
    bench.keys("1");
    bench.stage.shows("▲ 1 failed");
    bench.stage.shows("press 2 to see more");
    bench.keys("2");
    bench.key(End);
    bench.key(Enter);
    bench.stage.shows("What came of it");
    bench.key(Esc);
    bench.keys("5");
    assert!(
        !bench.stage.has("Starting demo failed"),
        "{}",
        bench.stage.text()
    );
}

#[test]
fn more_time_shows_the_new_end_and_what_it_adds_and_asks_once() {
    let mut bench = at("servers");
    let id = bench.started("demo");
    let end = |bench: &Bench| bench.fake.end_of(&bench.fake.left()[0].id).expect("an end");
    let before = end(&bench);
    bench.keys("e");
    bench.stage.shows("Let demo run longer");
    // Without a time there is nothing to agree to.
    assert!(!bench.stage.has("Enter go on"));
    bench.keys("1h");
    for words in [
        "New end",
        "It adds",
        "$0.36",
        "$1.08",
        "Left after it",
        "Enter go on",
    ] {
        bench.stage.shows(words);
    }
    for _ in 0..10 {
        bench.key(Enter);
    }
    bench.stage.shows("Let demo run until then?");
    assert_eq!((bench.orders(), end(&bench)), (0, before));
    bench.keys("yyyy");
    let job = bench.done();
    assert_eq!(job.state, State::Done, "{job:?}");
    assert_eq!(job.servers, [id]);
    assert_eq!(bench.orders(), 1);
    assert_eq!(
        end(&bench).duration_since(before),
        SignedDuration::from_hours(1)
    );
    bench.stage.shows("demo proved its new end");
}

#[test]
fn an_end_needs_the_whole_name_typed() {
    let mut bench = at("servers");
    bench.started("demo");
    bench.keys("x");
    bench.stage.shows("End this server");
    bench.stage.shows("Type its whole name: demo.");
    for typed in ["dem", "demo2", "Demo", ""] {
        for _ in 0..8 {
            bench.key(Backspace);
        }
        bench.keys(typed);
        assert!(!bench.stage.has("end now"), "{typed}");
        for _ in 0..5 {
            bench.key(Enter);
        }
        assert_eq!(bench.orders(), 0, "{typed}");
    }
    bench.keys("demo");
    bench.stage.shows("Enter end now");
    bench.key(Enter);
    bench.key(Enter);
    let job = bench.done();
    assert_eq!((job.state, bench.orders()), (State::Done, 1), "{job:?}");
    bench.stage.shows("demo is gone");
    assert_eq!(bench.fake.left(), []);
}

#[test]
fn two_with_one_name_need_the_id() {
    let mut bench = at("servers");
    bench.started("twin");
    let second = bench.started("twin");
    bench
        .stage
        .app
        .take(Msg::Key(KeyEvent::new(Home, KeyModifiers::NONE)));
    if bench.stage.selected() != second.to_string() {
        bench.key(Down);
    }
    assert_eq!(bench.stage.selected(), second.to_string());
    bench.keys("x");
    bench.stage.shows("2 open servers are called twin.");
    bench.keys("twin");
    bench.key(Enter);
    assert_eq!(bench.orders(), 0);
    for _ in 0..4 {
        bench.key(Backspace);
    }
    bench.keys(second.as_str());
    bench.key(Enter);
    assert_eq!(bench.done().servers, [second]);
    assert_eq!(bench.fake.left().len(), 1);
}

#[test]
fn several_end_only_when_each_was_picked_and_their_number_is_typed() {
    let mut bench = at("servers");
    for name in ["one", "two", "three"] {
        bench.started(name);
    }
    bench.key(Home);
    bench.keys(" ");
    bench.key(Down);
    bench.keys(" ");
    bench.stage.shows("2 picked");
    bench.keys("x");
    bench.stage.shows("End 2 servers");
    bench.stage.shows("Type how many servers this ends: 2.");
    bench.keys("3");
    bench.key(Enter);
    assert_eq!(bench.orders(), 0);
    bench.key(Backspace);
    bench.keys("2");
    bench.key(Enter);
    let job = bench.done();
    assert_eq!((job.state, job.servers.len()), (State::Done, 2), "{job:?}");
    bench.stage.shows("2 servers are gone");
    assert_eq!(bench.fake.left().len(), 1);
    bench.key(Esc);
    assert!(!bench.stage.has("picked"));
}

#[test]
fn what_another_computer_asked_for_has_no_way_to_be_changed() {
    let mut home = super::samples::full();
    for server in &mut home.servers {
        server.mine = false;
    }
    let mut stage = super::stage::Stage::new(home, SIZE, "servers");
    for page in ["list", "one server"] {
        for key in ["e", "x", " "] {
            assert_eq!(stage.keys(key), [], "{key} on {page}");
            assert!(stage.app.dialog.is_none(), "{key} on {page}");
            assert!(stage.app.desk.picked.is_empty(), "{key} on {page}");
        }
        for words in ["e longer", "x end", "Space pick"] {
            assert!(!stage.has(words), "{words} on {page}");
        }
        stage.key(Enter);
    }
    let level = stage.app.level().expect("a level");
    assert!(level.item.is_some(), "the page of one server was tried too");
}

#[test]
fn leaving_while_a_start_runs_asks_first_and_ctrl_c_twice_leaves() {
    for keys in ["qy", "cc"] {
        let mut bench = at("servers/start");
        bench.fill("demo");
        bench.fake.make_trouble(Operation::Start, Trouble::Silent);
        bench.key(Enter);
        bench.keys("y");
        bench.look();
        for key in keys.chars() {
            assert!(!bench.has_quit, "one key is not enough");
            if key == 'c' {
                let event =
                    KeyEvent::new(crossterm::event::KeyCode::Char('c'), KeyModifiers::CONTROL);
                let effects = bench.stage.app.take(Msg::Key(event));
                bench.act(effects);
            } else {
                bench.keys(&key.to_string());
            }
            if !bench.has_quit {
                bench.stage.shows("Leave while this is at work?");
                bench.stage.shows("Starting demo");
            }
        }
        assert!(bench.has_quit, "{keys}");
        bench.jobs.close();
        bench.done();
        assert_eq!(bench.fake.left(), []);
    }
}

#[test]
fn a_type_can_be_found_in_the_list_and_the_account_and_how_it_is_paid_are_steps() {
    let mut bench = at("servers/start");
    bench.stage.shows("work, your default");
    // Before the accounts stands the word that leaves the choice to anyrig.
    bench.key(Right);
    assert_eq!(bench.stage.app.desk.form.form.account, "any");
    bench.key(Right);
    bench.stage.shows("play");
    bench.key(Left);
    bench.key(Left);
    bench.key(Down);
    bench.key(Enter);
    bench.stage.shows("t3.small  $0.36/h");
    bench.keys("zz");
    bench
        .stage
        .shows("The account has none with these letters there.");
    bench.key(Backspace);
    bench.key(Backspace);
    bench.keys("small");
    bench.key(Down);
    bench.key(Enter);
    assert_eq!(bench.stage.app.desk.form.form.server_type, "t3.small");
    bench.key(Down);
    bench.key(Down);
    bench.key(Right);
    bench.stage.shows("‹ spot ›");
    bench.key(Up);
}

#[test]
fn the_price_is_asked_for_again_when_it_is_old() {
    let mut bench = at("servers/start");
    bench.fill("demo");
    let quotes = |bench: &Bench| {
        let is_one = |ask: &&Ask| matches!(ask, Ask::QuoteStart(_));
        bench.asked.iter().filter(is_one).count()
    };
    let before = quotes(&bench);
    bench.fake.pass_time(SignedDuration::from_secs(30));
    bench.look();
    assert_eq!(quotes(&bench), before);
    bench.stage.shows(&time(120));
    bench.fake.pass_time(SignedDuration::from_mins(5));
    bench.look();
    assert_eq!(quotes(&bench), before + 1);
    bench.stage.shows(&time(125));
}

/// The price on the form is the one of the start, so what is sent to the internet is in it from the first moment.
#[test]
fn announced_traffic_is_a_part_of_the_price_and_goes_with_the_start() {
    let mut bench = at("servers/start");
    let usd = |cents: u64| anyrig_types::money::Usd::from_micros(cents * 10_000);
    bench.fake.costs_beside(usd(0), usd(1));
    bench.fill("demo");
    bench.key(Home);
    bench.key(Down);
    bench.down_to_the_time();
    bench.key(Down);
    bench.key(Enter);
    bench.keys("100G");
    bench.key(Enter);
    // $0.72 for two hours, and a dollar for 100 GiB.
    for words in ["Traffic out       100G", "$1.72", "$8.28 of $10.00"] {
        bench.stage.shows(words);
    }
    bench.key(End);
    bench.key(Enter);
    bench.stage.shows("counted whole from the start");
    bench.keys("y");
    assert_eq!(bench.done().state, State::Done);
    bench.key(Esc);
    bench.stage.shows("$8.28 left");
}
