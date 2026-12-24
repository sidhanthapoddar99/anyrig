//! The shape of every JSON answer, as files that other programs can test against. This test compares them
//! with the code. After a wanted change, write them again: ANYRIG_WRITE_SCHEMAS=1 cargo test -p anyrig schemas

use std::{env, fs, path::Path};

use anyrig_inventory::view::Snapshot;
use anyrig_service::{Entered, Pages};
use anyrig_types::answer::{Envelope, Version};
use schemars::{Schema, schema_for};

use crate::commands::{
    config::Settings, serve::Serving, status::Status, uninstall::Uninstalled, update::Updated,
};

#[test]
fn the_schema_files_match_the_answers() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let all: [(&str, Schema); 9] = [
        ("version", schema_for!(Envelope<Version>)),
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
        let path = folder.join(format!("{name}.json"));
        let new = serde_json::to_string_pretty(schema).expect("a schema is JSON") + "\n";
        if env::var_os("ANYRIG_WRITE_SCHEMAS").is_some() {
            fs::write(&path, &new).expect("written");
        }
        assert_eq!(
            fs::read_to_string(&path).unwrap_or_default(),
            new,
            "{name}.json is out of date"
        );
    }
    assert_eq!(
        fs::read_dir(folder).expect("the folder").count(),
        all.len(),
        "a schema of no answer is left"
    );
}
