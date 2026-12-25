//! The rule by which the provider deletes old saves by itself. It takes what anyrig saves and never a person's file.

use anyrig_types::{cause::Cause, kept::SAVES};
use serde_json::json;

use super::{DAY, Keeps};

/// The bucket was made for two days, and the last one counts whole.
const DAYS: u32 = 3;

fn with_saves() -> (Keeps, String) {
    let keeps = Keeps::new();
    keeps.make("saves", &["--for", "saves", "--keep-for", "2d"]);
    let place = keeps.place("bucket", "saves");
    (keeps, place)
}

fn own() -> (String, u32) {
    (SAVES.to_owned(), DAYS)
}

#[test]
fn only_what_anyrig_saves_goes_by_its_age() {
    let (keeps, place) = with_saves();
    let cloud = keeps.computer.cloud();
    assert_eq!(cloud.age_rules(&place), [own()]);
    let save = format!("{SAVES}job/a/0001");
    cloud.put_by_hand(&place, &save, "half of the work");
    cloud.put_by_hand(&place, "thesis", "the only copy");
    cloud.pass_time(DAY * 2);
    assert_eq!(keeps.files("saves"), [save, "thesis".to_owned()]);
    cloud.pass_time(DAY);
    assert_eq!(keeps.files("saves"), ["thesis"]);
    // A bucket for files has no such rule.
    keeps.make("files", &[]);
    assert_eq!(cloud.age_rules(&keeps.place("bucket", "files")), []);
}

/// The plan says it before anybody agrees.
#[test]
fn a_person_reads_which_files_go_by_their_age() {
    let keeps = Keeps::new();
    let words = ["bucket", "make", "saves", "--for", "saves", "--dry-run"];
    let said = keeps.computer.run(&words);
    let said = crate::computer::text(&said.stdout);
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains(SAVES) && said.contains("no other file"),
        "{said}"
    );
}

/// An older anyrig wrote its rule for the whole bucket.
#[test]
fn the_next_look_takes_a_wider_rule_of_anyrig_s_away() {
    let (keeps, place) = with_saves();
    let cloud = keeps.computer.cloud();
    cloud.adds_age_rule(&place, None, "", DAYS);
    keeps.settles();
    assert_eq!(cloud.age_rules(&place), [own()]);
    // The date moves, and the rule with it.
    let words = ["bucket", "keep", "saves", "--for", "9d"];
    keeps.computer.result(&words);
    assert_eq!(cloud.age_rules(&place), [(SAVES.to_owned(), 10)]);
}

#[test]
fn a_rule_of_a_person_stays_and_is_named_only_when_it_takes_a_save_too_early() {
    let (keeps, place) = with_saves();
    let cloud = keeps.computer.cloud();
    cloud.adds_age_rule(&place, Some("photos"), "photos/", 1);
    cloud.adds_age_rule(&place, Some("late"), "", 30);
    assert_eq!(keeps.settles()["settled"], json!([]));
    cloud.adds_age_rule(&place, Some("tidy"), "", 1);
    let after = keeps.settles();
    let settled = &after["settled"][0];
    assert_eq!(settled["outcome"], "noted", "{after}");
    let why = settled["problem"]["message"].to_string();
    assert!(
        why.contains("tidy, after 1 day") && !why.contains("late"),
        "{why}"
    );
    let rules = cloud.age_rules(&place);
    let theirs = [("photos/", 1), ("", 30), ("", 1)].map(|(at, days)| (at.to_owned(), days));
    assert_eq!(rules, [&theirs[..], &[own()]].concat());
    // The one who asks for more days hears it too.
    let words = ["bucket", "keep", "saves", "--for", "9d"];
    let kept = keeps.computer.result(&words);
    assert_eq!(kept["settled"][0]["outcome"], "noted", "{kept}");
}

#[test]
fn nobody_copies_a_file_to_where_it_would_go_by_its_age() {
    let (keeps, place) = with_saves();
    let from = keeps.write("data/a", "text");
    let to = format!("bucket:saves/{SAVES}mine");
    let copy = ["bucket", "copy", from.as_str(), to.as_str(), "--yes"];
    keeps.computer.refused(&copy, Cause::Usage);
    assert_eq!(keeps.computer.cloud().files_in(&place).len(), 0);
    // Beside the saves it is free, and in a bucket for files everywhere.
    keeps.make("files", &[]);
    for to in [
        "bucket:saves/anyrig".to_owned(),
        to.replace("bucket:saves", "bucket:files"),
    ] {
        keeps.computer.result(&["bucket", "copy", &from, &to]);
    }
}

/// They are anyrig's own, so nobody has to say that they may go.
#[test]
fn a_bucket_goes_at_its_date_with_the_saves_in_it() {
    let (keeps, place) = with_saves();
    let cloud = keeps.computer.cloud();
    cloud.pass_time(DAY * 2);
    cloud.put_by_hand(
        &place,
        &format!("{SAVES}job/a/0001"),
        "younger than the rule",
    );
    let after = keeps.settles();
    assert_eq!(after["settled"][0]["outcome"], "past-its-date", "{after}");
    keeps.agrees();
}
