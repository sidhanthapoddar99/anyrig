//! The shape of every JSON answer, as files that other programs can test against. These tests compare them
//! with the code. The list of pages and the words of a form are the same in every anyrig of one version, so
//! they stand there whole. After a wanted change, write them again:
//! ANYRIG_WRITE_SCHEMAS=1 cargo test -p anyrig schemas

use std::{env, fs, path::Path};

use anyrig_actions::{
    covers,
    end::Downed,
    extend::Extended,
    form::{Field, paid},
    jobs::{EndQuote, ExtendQuote, Job, Offered, StartQuote, State, StepState},
    start::Rented,
};
use anyrig_inventory::view::{Snapshot, Span};
use anyrig_service::{Entered, Live, PAGES, Pages};
use anyrig_types::{
    answer::{Envelope, Version},
    server::Capacity,
};
use schemars::{Schema, schema_for};
use serde::Serialize;
use serde_json::json;

use crate::commands::{
    config::Settings, exec::Executed, history::Past, ps::Listed, pull::Fetched, push::Sent,
    serve::Serving, status::Status, uninstall::Uninstalled, update::Updated,
};

#[test]
fn the_schema_files_match_the_answers() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let all: [(&str, Schema); 23] = [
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
        ("live", schema_for!(Envelope<Live>)),
        ("job", schema_for!(Envelope<Job>)),
        ("start-quote", schema_for!(Envelope<StartQuote>)),
        ("offers", schema_for!(Envelope<Vec<Offered>>)),
        ("extend-quote", schema_for!(Envelope<ExtendQuote>)),
        ("end-quote", schema_for!(Envelope<EndQuote>)),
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

/// Every screen draws its form and its work with these words.
#[test]
fn the_words_file_matches_the_words() {
    let field =
        |field: Field| json!({"field": field, "title": field.title(), "help": field.help()});
    let capacities = [Capacity::OnDemand, Capacity::Spot];
    let capacity = |it: Capacity| json!({"is": it, "word": paid(it)});
    let states = [
        State::Running,
        State::Stopping,
        State::Done,
        State::Stopped,
        State::Failed,
    ];
    let state = |it: State| json!({"is": it, "word": it.word()});
    let spans = [Span::Day, Span::Month];
    let covered = |it: Span| json!([covers(None, it), covers(Some("work"), it)]);
    let words = json!({
        "fields": Field::ALL.map(field),
        "capacities": capacities.map(capacity),
        "states": states.map(state),
        "steps": [StepState::ToDo, StepState::Now, StepState::Done, StepState::NotDone],
        "covers": spans.map(covered),
    });
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/samples/words.json");
    compare(&path, &words);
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
