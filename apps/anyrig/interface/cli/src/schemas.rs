//! The shape of every JSON answer, as files that other programs can test against. This test compares them
//! with the code, and so is the page list, which is the same in every anyrig of one version. After a wanted change, write them again: ANYRIG_WRITE_SCHEMAS=1 cargo test -p anyrig schemas

use std::{env, fs, path::Path};

use anyrig_inventory::view::Snapshot;
use anyrig_service::{Entered, PAGES, Pages};
use anyrig_types::answer::{Envelope, Version};
use schemars::{Schema, schema_for};
use serde::Serialize;

use crate::commands::{
    config::Settings, down::Downed, exec::Executed, extend::Extended, history::Past, ps::Listed,
    pull::Fetched, push::Sent, serve::Serving, status::Status, uninstall::Uninstalled, up::Rented,
    update::Updated,
};

#[test]
fn the_schema_files_match_the_answers() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let all: [(&str, Schema); 17] = [
        ("version", schema_for!(Envelope<Version>)),
        ("up", schema_for!(Envelope<Rented>)),
        ("ps", schema_for!(Envelope<Listed>)),
        ("extend", schema_for!(Envelope<Extended>)),
        ("down", schema_for!(Envelope<Downed>)),
        ("push", schema_for!(Envelope<Sent>)),
        ("pull", schema_for!(Envelope<Fetched>)),
        ("exec", schema_for!(Envelope<Executed>)),
        ("history", schema_for!(Envelope<Past>)),
        ("status", schema_for!(Envelope<Status>)),
        ("config-show", schema_for!(Envelope<Settings>)),
        ("serve", schema_for!(Envelope<Serving>)),
        ("update", schema_for!(Envelope<Updated>)),
        ("uninstall", schema_for!(Envelope<Uninstalled>)),
        ("pages", schema_for!(Envelope<Pages>)),
        ("snapshot", schema_for!(Envelope<Snapshot>)),
        ("sign-in", schema_for!(Envelope<Entered>)),
    ];
    for (name, schema) in &all {
        compare(&folder.join(format!("{name}.json")), schema);
    }
    let files = fs::read_dir(folder)
        .expect("the folder")
        .filter(|one| one.as_ref().is_ok_and(|one| one.path().is_file()));
    assert_eq!(files.count(), all.len(), "a schema of no answer is left");
}

#[test]
fn the_page_list_file_matches_the_pages() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/samples/pages.json");
    compare(&path, &Envelope::new(Ok(PAGES)));
}

fn compare(path: &Path, answer: &impl Serialize) {
    let new = serde_json::to_string_pretty(answer).expect("it is JSON") + "\n";
    if env::var_os("ANYRIG_WRITE_SCHEMAS").is_some() {
        fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        fs::write(path, &new).expect("written");
    }
    assert_eq!(
        fs::read_to_string(path).unwrap_or_default(),
        new,
        "{} is out of date",
        path.display()
    );
}
