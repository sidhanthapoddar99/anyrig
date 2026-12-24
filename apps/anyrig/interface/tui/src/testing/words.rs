//! What the pages say about money and about when a server ends. A wrong word here costs somebody money.

use anyrig_inventory::view::Snapshot;
use anyrig_types::{money::Usd, server::ServerState};
use crossterm::event::KeyCode::Enter;

use super::{samples, stage::Stage};

const SIZE: (u16, u16) = (120, 40);

/// The page of one server.
fn opened(home: &Snapshot, name: &str, page: &str, size: (u16, u16)) -> Stage {
    let mut stage = Stage::new(home.clone(), size, page);
    stage.keys(&format!("/{name}"));
    stage.key(Enter);
    stage.key(Enter);
    stage
}

#[test]
fn money_set_aside_is_never_called_the_most_it_can_cost() {
    let home = samples::full();
    for (name, is_final_unknown) in [
        ("loom-bench", false),
        ("old-crawler", true),
        ("data-pack", true),
    ] {
        let stage = opened(&home, name, "servers", SIZE);
        stage.shows("Money set aside");
        stage.shows(", for the time until");
        assert!(!stage.has("At most"), "{}", stage.text());
        assert_eq!(stage.has("Final cost"), is_final_unknown, "{name}");
        assert_eq!(stage.has("not known yet"), is_final_unknown, "{name}");
    }
    let gone = home.servers.iter().find(|it| it.state == ServerState::Gone);
    let name = &gone.expect("a server that is gone").name;
    let stage = opened(&home, name, "servers/past", SIZE);
    stage.shows("The provider says that it is gone.");
    assert!(!stage.has("set aside") && !stage.has("Final cost") && !stage.has("bills"));
}

#[test]
fn an_end_that_is_not_proved_has_no_countdown_anywhere() {
    let home = samples::full();
    let open = home.servers.iter().filter(|it| it.open);
    let names: Vec<_> = open
        .filter(|it| it.proved_end.is_none())
        .map(|it| it.name.as_str())
        .collect();
    assert!(!names.is_empty());
    for name in names {
        for size in [(80, 24), SIZE] {
            let stage = opened(&home, name, "servers", size);
            stage.shows("Ends by itself");
            stage.shows("not proved. The planned end is");
            assert!(!stage.has("Time left"), "{}", stage.text());
        }
        // In the list, and beside it in a wide window.
        for width in [80, 120, 200] {
            let stage = Stage::new(home.clone(), (width, 60), "servers");
            let text = stage.text();
            let row = text.lines().find(|line| line.contains(name));
            assert!(row.is_some_and(|row| row.contains("not proved")), "{text}");
        }
    }
}

#[test]
fn a_match_out_of_sight_says_which_value_it_is() {
    let mut stage = Stage::new(samples::full(), (80, 24), "servers");
    stage.keys("/loom");
    stage.shows("└ project: loom");
    let text = stage.text();
    // Its own name says why it is there.
    let mut after = text.lines().skip_while(|line| !line.contains("loom-bench"));
    let after = after.nth(1).unwrap_or_default().to_owned();
    assert!(!after.contains('└'), "{text}");
    let wide = Stage::new(samples::full(), (200, 60), "servers");
    assert!(!wide.has("└"));
}

#[test]
fn the_order_goes_only_through_columns_in_sight() {
    let mut stage = Stage::new(samples::full(), (80, 24), "servers");
    stage.shows("s sort");
    let hidden = [
        "by project",
        "by type",
        "by provider",
        "by region",
        "by age",
    ];
    let mut orders = 0;
    loop {
        stage.keys("s");
        assert!(
            !hidden.iter().any(|word| stage.has(word)),
            "{}",
            stage.text()
        );
        if !stage.has(" · by ") {
            break;
        }
        orders += 1;
    }
    assert_eq!(orders, stage.app.shown.main.columns.len());
}

#[test]
fn the_menu_says_what_is_left_and_when_it_is_nearly_gone() {
    let mut home = samples::full();
    let stage = Stage::new(home.clone(), SIZE, "servers");
    stage.shows("$18.10 left");
    stage.shows("of $40.00");
    assert!(!stage.has("nearly full"));
    home.limits[0].used = Usd::from_micros(25_000_000);
    home.limits[0].left = Some(Usd::from_micros(3_580_000));
    let stage = Stage::new(home.clone(), SIZE, "servers");
    stage.shows("$3.58 left");
    stage.shows("▲ nearly full");
    home.limits[0].used = Usd::from_micros(30_000_000);
    home.limits[0].left = Some(Usd::ZERO);
    let stage = Stage::new(home, SIZE, "servers");
    stage.shows("$0.00 left");
    stage.shows("▲ no room left");
}

#[test]
fn a_server_shows_what_is_still_set_aside_and_not_all_that_ever_was() {
    let mut home = samples::full();
    let server = home.servers.iter_mut().find(|it| it.name == "loom-bench");
    let server = server.expect("a server that runs");
    server.most_it_can_cost = Usd::parse("6.57");
    server.still_reserved = Usd::parse("1.23");
    let stage = opened(&home, "loom-bench", "servers", SIZE);
    stage.shows("$1.23, for the time until");
    assert!(!stage.has("6.57"), "{}", stage.text());
}

#[test]
fn an_open_server_that_cannot_be_read_is_counted_everywhere() {
    let mut home = samples::empty();
    home.open_servers = 1;
    home.spending.open_at_least = true;
    home.spending.at_least = true;
    for limit in &mut home.limits {
        limit.at_least = true;
    }
    let stage = Stage::new(home.clone(), SIZE, "overview");
    for words in ["●1", "● 1 server", "at least $0.00/h", "≥ $0.00/h"] {
        stage.shows(words);
    }
    assert!(!stage.has("Begin here"), "{}", stage.text());
    let stage = Stage::new(home, SIZE, "servers");
    stage.shows("No open server can be read. Press H");
    let mut home = samples::full();
    home.open_servers += 2;
    Stage::new(home, SIZE, "servers").shows("2 more cannot be read");
}

#[test]
fn what_is_set_aside_is_the_least_it_can_be_beside_a_cap_that_cannot_be_told() {
    let mut home = samples::full();
    home.spending.open_at_least = true;
    let stage = Stage::new(home.clone(), SIZE, "spending/limits");
    stage.shows("╍ at least $11.42");
    let stage = Stage::new(home, SIZE, "spending/cost");
    stage.shows("at least $11.42");
    stage.shows("at least $4.95032/h");
}

#[test]
fn caps_accounts_and_defaults_are_not_known_beside_a_file_that_cannot_be_read() {
    let home = samples::wrong_file();
    Stage::new(home.clone(), SIZE, "spending/limits")
        .shows("Your caps are in that file, so they are not known.");
    for page in ["accounts/cloud", "settings/limits", "settings/general"] {
        let stage = Stage::new(home.clone(), SIZE, page);
        stage.shows("not known");
        assert!(!stage.has("No account"), "{}", stage.text());
    }
}

#[test]
fn no_tile_cuts_its_words() {
    let mut home = samples::full();
    for is_whole in [true, false] {
        home.spending.open_at_least = !is_whole;
        for limit in &mut home.limits {
            limit.at_least |= !is_whole;
        }
        for page in ["overview", "spending/cost"] {
            for width in [80, 100, 120, 132, 160, 200] {
                let stage = Stage::new(home.clone(), (width, 40), page);
                let tiles = stage.text().lines().skip(2).take(9).collect::<String>();
                assert!(!tiles.contains('…'), "{page} at {width}\n{}", stage.text());
            }
        }
    }
}
