//! What a person does, step by step, and what they see then.

use anyrig_inventory::view::Span;
use anyrig_types::cause::{Cause, Refusal};
use crossterm::event::{
    KeyCode::{Backspace, Down, End, Enter, Esc, Left, Right, Tab},
    MouseEventKind,
};
use jiff::SignedDuration;
use serde_json::{Value, json};

use super::{samples, stage::Stage};
use crate::{
    app::msg::{Effect, Msg},
    theme::{Depth, Ground, Role},
};

const SIZE: (u16, u16) = (120, 40);

fn open(page: &str) -> Stage {
    Stage::new(samples::full(), SIZE, page)
}

fn change(key: &'static str, value: Value) -> Vec<Effect> {
    vec![Effect::Change { key, value }]
}

/// The caps page, with the cap of a day selected.
fn at_the_day_cap() -> Stage {
    let mut stage = open("settings/limits");
    stage.keys("jj");
    assert_eq!(stage.selected(), "caps.day");
    stage
}

#[test]
fn raising_a_cap_asks_once_and_lowering_it_does_not() {
    let mut stage = at_the_day_cap();
    stage.key(Enter);
    assert_eq!(stage.keys("400"), []);
    assert_eq!(stage.key(Enter), []);
    stage.shows("Raise the cap on the last 24 hours, for all accounts");
    stage.shows("together, from $40.00 to $400.00? Other caps still apply.");
    // No sends nothing, and yes sends it once.
    assert_eq!(stage.key(Esc), []);
    stage.key(Enter);
    // Enter sent the amount, so a second one by accident must not answer the question.
    assert_eq!(stage.key(Enter), []);
    assert_eq!(stage.keys("y"), change("caps.day", json!("400")));
    stage.shows("Saved. Dollars a day is now: $400.00");

    let mut stage = at_the_day_cap();
    stage.key(Enter);
    stage.keys("4");
    assert_eq!(stage.key(Enter), change("caps.day", json!("4")));
}

#[test]
fn removing_a_cap_asks_too() {
    let mut stage = at_the_day_cap();
    assert_eq!(stage.keys("d"), []);
    stage.shows("Remove the cap of $40.00 on the last 24 hours, for all");
    stage.shows("accounts together? Other caps still apply.");
    assert_eq!(stage.key(Enter), []);
    assert_eq!(stage.keys("y"), change("caps.day", Value::Null));

    let mut stage = at_the_day_cap();
    stage.key(Enter);
    stage.key(Backspace);
    assert_eq!(stage.key(Enter), []);
    stage.shows("Remove the cap of $40.00 on the last 24 hours");
    assert_eq!(stage.key(Esc), []);
    assert_eq!(stage.selected(), "caps.day");

    let mut home = samples::full();
    home.limits
        .retain(|limit| limit.span == Span::Day && limit.account.is_none());
    let mut stage = Stage::new(home, SIZE, "settings/limits");
    stage.keys("jjd");
    stage.shows("There is no other cap.");
}

#[test]
fn a_refused_value_keeps_the_dialog_and_what_was_typed() {
    let mut stage = at_the_day_cap();
    stage.key(Enter);
    stage.keys("40x");
    assert_eq!(stage.key(Enter), change("caps.day", json!("40x")));
    stage.shows("caps.day does not take \"40x\"");
    stage.shows("To fix it: Give another value");
    stage.key(Backspace);
    assert!(!stage.has("does not take"));
    assert_eq!(stage.key(Enter), change("caps.day", json!("40")));
}

/// Until the answer comes, a second Enter must not save a second time.
#[test]
fn nothing_is_sent_twice_while_it_is_saved() {
    let mut stage = at_the_day_cap();
    stage.key(Enter);
    stage.keys("4");
    let enter = || Msg::Key(Enter.into());
    assert_eq!(stage.app.take(enter()).len(), 1);
    assert_eq!(stage.app.take(enter()), []);
    assert_eq!(stage.app.take(Msg::Key(Esc.into())), []);
    assert!(stage.app.dialog.is_some());
}

#[test]
fn a_switch_and_a_choice_change_at_once() {
    let mut stage = open("settings/general");
    assert_eq!(stage.key(Right), change("tui.theme", json!("dark")));
    assert_eq!(stage.key(Left), change("tui.theme", json!("auto")));
    stage.keys("jj");
    let mut effects = change("tui.mouse", json!(false));
    assert_eq!(stage.key(Enter), effects);
    // The mouse itself follows as soon as the change is there.
    effects = stage.app.take(Msg::Read(Ok(Box::new(samples::full()))));
    assert_eq!(effects, [Effect::Mouse(true)]);
}

#[test]
fn the_colours_follow_the_word_and_come_back_when_it_is_left() {
    let mut stage = open("settings/general");
    stage.key(Enter);
    stage.key(Down);
    stage.key(Down);
    assert_eq!(stage.app.theme().ground, Ground::Light);
    assert_eq!(stage.key(Esc), []);
    assert_eq!(stage.app.theme().ground, Ground::Dark);
}

#[test]
fn a_paste_is_text_for_an_input_and_never_keys() {
    let mut stage = open("servers");
    let before = stage.text();
    assert_eq!(stage.app.take(Msg::Paste("q\r0d\u{3}".to_owned())), []);
    assert_eq!(stage.text(), before);

    let mut stage = at_the_day_cap();
    stage.key(Enter);
    assert_eq!(stage.app.take(Msg::Paste("5\r\n\u{1b}[A".to_owned())), []);
    assert!(
        stage.app.dialog.is_some(),
        "a line end in a paste is no Enter"
    );
}

#[test]
fn the_selection_stays_on_its_server_when_the_list_changes() {
    let mut stage = open("servers");
    stage.keys("jj");
    let before = stage.selected();
    let mut new = samples::full();
    new.servers.remove(0);
    new.servers.reverse();
    stage.app.take(Msg::Read(Ok(Box::new(new.clone()))));
    assert_eq!(stage.selected(), before);
    // Its server is gone, so another one is selected and nothing is lost.
    new.servers
        .retain(|server| !before.contains(&server.id.to_string()));
    stage.app.take(Msg::Read(Ok(Box::new(new))));
    assert_ne!(stage.selected(), before);
    assert_ne!(stage.selected(), "");
}

/// Its state and its money stand at the top, and the first row that can be opened far below.
#[test]
fn an_opened_server_begins_at_its_top_and_is_read_down_to_its_runs() {
    let mut stage = Stage::new(samples::full(), (80, 24), "servers");
    stage.key(Down);
    stage.key(Enter);
    stage.shows("◑ ending");
    stage.shows("Time left");
    assert!(
        !stage.has("Enter open"),
        "nothing that can be opened is in sight"
    );
    let mut steps = 0;
    while !stage.has("▌✓ done") {
        assert_eq!(stage.key(Down), []);
        steps += 1;
        assert!(steps < 60, "{}", stage.text());
    }
    stage.shows("Enter open");
    assert!(steps > 5, "it jumped over what stands between");
}

#[test]
fn an_opened_server_that_vanishes_is_no_harm() {
    let mut stage = open("servers");
    stage.key(Enter);
    let mut new = samples::full();
    new.servers.clear();
    new.open_servers = 0;
    stage.app.take(Msg::Read(Ok(Box::new(new))));
    stage.text();
    stage.key(Esc);
    stage.shows("anyrig has no open server");
}

#[test]
fn old_numbers_stay_and_say_that_they_are_old() {
    let mut stage = open("servers");
    let failed = Refusal::new(Cause::Internal, "The database cannot be read", "Try again");
    stage.app.take(Msg::Read(Err(failed)));
    stage
        .app
        .take(Msg::Tick(samples::now() + SignedDuration::from_secs(90)));
    stage.shows("old-crawler");
    stage.shows("These numbers are old. The database cannot be read");
    stage.shows("1m 30s ago");
    stage.app.take(Msg::Read(Ok(Box::new(samples::full()))));
    assert!(!stage.has("These numbers are old"));
}

/// A read can begin before a change and end after it.
#[test]
fn an_older_reading_never_replaces_a_newer_one() {
    let mut stage = open("servers");
    let mut old = samples::empty();
    old.read_at = samples::now() - SignedDuration::from_secs(1);
    stage.app.take(Msg::Read(Ok(Box::new(old))));
    stage.shows("old-crawler");
}

#[test]
fn when_nothing_could_be_read_it_says_why_and_how_to_fix_it() {
    let mut stage = Stage::with(None, SIZE, "servers", (Depth::Full, None));
    let failed = Refusal::new(
        Cause::Internal,
        "The database is in use",
        "Close the other one",
    );
    stage.app.take(Msg::Read(Err(failed)));
    stage.shows("The database is in use");
    stage.shows("Close the other one");
    assert!(!stage.has("$0.00"), "{}", stage.text());
}

#[test]
fn a_search_finds_every_word_and_ends_with_esc() {
    let mut stage = open("servers");
    stage.keys("/loom ci");
    stage.shows("ci-linux");
    assert!(!stage.has("loom-bench"));
    stage.key(Enter);
    assert!(stage.has("ci-linux") && !stage.has("loom-bench"));
    stage.key(Esc);
    stage.shows("loom-bench");
}

#[test]
fn help_goes_back_to_where_the_person_was() {
    let mut stage = open("servers/past");
    stage.keys("?");
    stage.shows("Keys everywhere");
    stage.keys("?");
    stage.shows("Past  What ran before");
}

#[test]
fn the_first_click_selects_and_the_second_one_opens() {
    let mut stage = open("servers");
    stage.click("loom-bench");
    let clicked = stage.selected();
    assert!(clicked.contains("0404040404") || stage.has("▌● running        loom-bench"));
    stage.click("loom-bench");
    stage.shows("Running › loom-bench");
}

#[test]
fn tabs_the_menu_and_the_footer_take_clicks() {
    let mut stage = open("servers");
    stage.click("Past");
    stage.shows("fuzz-night");
    stage.click("Spending");
    stage.shows("What did I spend");
    stage.click("Limits");
    stage.shows("All accounts together");
    assert_eq!(stage.click("q quit"), [Effect::Quit]);
}

#[test]
fn a_click_on_a_head_sorts_and_a_second_one_turns_it() {
    let mut stage = open("servers");
    let order = |stage: &Stage| (stage.find("atlas-train").1, stage.find("tile-render").1);
    stage.click("NAME");
    let (first, second) = order(&stage);
    assert!(first < second);
    stage.click("NAME");
    let (first, second) = order(&stage);
    assert!(first > second);
}

#[test]
fn the_wheel_moves_what_it_is_over_and_a_key_brings_the_selection_back() {
    let mut stage = Stage::new(samples::full(), (80, 22), "overview");
    let before = stage.selected();
    for _ in 0..7 {
        stage.mouse(MouseEventKind::ScrollDown, (40, 12));
    }
    assert!(!stage.has("old-crawler"));
    assert_eq!(stage.selected(), before);
    stage.key(Down);
    stage.shows("data-pack");
}

#[test]
fn the_end_of_every_page_can_be_reached() {
    for page in super::stage::addresses() {
        let mut stage = Stage::new(samples::full(), (80, 22), &page);
        for _ in 0..6 {
            stage.key(End);
            stage.keys("jjjjjjjjjjjjjjj");
        }
        assert!(
            !stage.has("lines below") && !stage.has("line below"),
            "{}",
            stage.text()
        );
    }
}

/// The colours of what a person must see first. Text alone would not show that one got lost.
#[test]
fn what_is_good_or_bad_has_its_colour_everywhere() {
    let stage = Stage::new(samples::full(), (200, 60), "overview");
    let buffer = stage.buffer();
    let theme = stage.app.theme();
    for (words, role) in [
        ("● 6 servers", Role::Good),
        ("▲ 1 problem", Role::Bad),
        ("▲ past its end", Role::Bad),
        ("◑ ending", Role::Warn),
        ("Money", Role::Dim),
        ("of $40.00", Role::Dim),
        ("✗ exit 1", Role::Bad),
    ] {
        let color = buffer[stage.find(words)].fg;
        assert_eq!(Some(color), theme.style(role).fg, "{words}");
    }
}

#[test]
fn planned_pages_say_so_and_take_no_change() {
    let mut stage = open("nodes/sharing");
    stage.shows("Phase 6");
    stage.shows("○ off");
    for key in [Enter, Right, Down, Tab] {
        assert_eq!(stage.key(key), []);
    }
}

#[test]
fn times_follow_the_computer_to_another_zone() {
    let mut stage = open("servers");
    stage.key(Enter);
    let before = stage.text();
    let zone = jiff::tz::TimeZone::fixed(jiff::tz::offset(5));
    stage.app.take(Msg::Zone(zone));
    assert_ne!(stage.text(), before);
}
