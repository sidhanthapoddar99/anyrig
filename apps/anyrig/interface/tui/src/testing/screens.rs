//! Kept screens, for a person to read and to see in a change what became different. After a wanted change,
//! write them again with `ANYRIG_WRITE_SCREENS=1 cargo test -p anyrig-tui screens`.

use std::{env, fs, path::Path};

use crossterm::event::KeyCode::{Down, Enter};

use super::{samples, stage::Stage};

fn check(name: &str, stage: &Stage) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("screens");
    let file = folder.join(format!("{name}.txt"));
    let now = stage.text();
    if env::var_os("ANYRIG_WRITE_SCREENS").is_some() {
        fs::create_dir_all(&folder).expect("a folder");
        fs::write(&file, &now).expect("written");
        return;
    }
    let kept = fs::read_to_string(&file).unwrap_or_default();
    assert!(
        kept == now,
        "{name} is not as it was kept. If that is wanted, write the screens again:\n\
         ANYRIG_WRITE_SCREENS=1 cargo test -p anyrig-tui screens\n\n{now}"
    );
}

const PAGES: [&str; 12] = [
    "overview",
    "servers/running",
    "servers/past",
    "runs/commands",
    "spending/cost",
    "spending/limits",
    "accounts/cloud",
    "settings/general",
    "settings/limits",
    "health",
    "help",
    "nodes/sharing",
];

#[test]
fn the_pages_look_as_they_were_kept() {
    for (width, height) in [(80, 24), (120, 40)] {
        for page in PAGES {
            let stage = Stage::new(samples::full(), (width, height), page);
            let name = page.replace('/', "-");
            check(&format!("{width}x{height}-{name}"), &stage);
        }
    }
}

#[test]
fn a_new_computer_a_wrong_file_and_what_is_opened_look_as_they_were_kept() {
    check(
        "120x40-new-computer",
        &Stage::new(samples::empty(), (120, 40), "overview"),
    );
    check(
        "120x40-wrong-file",
        &Stage::new(samples::wrong_file(), (120, 40), "settings/limits"),
    );
    let mut stage = Stage::new(samples::full(), (120, 40), "servers");
    stage.key(Enter);
    check("120x40-server", &stage);
    let mut stage = Stage::new(samples::full(), (120, 40), "runs/commands");
    stage.key(Enter);
    check("120x40-command", &stage);
    let mut stage = Stage::new(samples::full(), (200, 60), "servers");
    stage.key(Down);
    check("200x60-servers-running", &stage);
    let mut stage = Stage::new(samples::full(), (120, 40), "settings");
    stage.key(Enter);
    check("120x40-choosing-colours", &stage);
}
