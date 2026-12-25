//! When something kept goes: at its date, by a person's word, and never with a file or a thing that is not anyrig's.
//! And that it stays in sight until then.

use std::fs;

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use serde_json::json;

use super::{DAY, Keeps};
use crate::computer::text;

#[test]
fn a_bucket_for_files_outlives_its_date_and_one_for_saves_does_not() {
    let keeps = Keeps::new();
    keeps.make("files", &["--keep-for", "2d"]);
    keeps.make("saves", &["--for", "saves", "--keep-for", "2d"]);
    let from = keeps.write("data/a", "text");
    for name in ["files", "saves"] {
        keeps
            .computer
            .result(&["bucket", "copy", &from, &format!("bucket:{name}")]);
    }
    keeps.computer.cloud().pass_time(DAY * 3);
    let after = keeps.settles();
    let settled = &after["settled"][0];
    assert_eq!(settled["outcome"], "past-its-date", "{after}");
    let left = keeps.open("bucket");
    assert_eq!((left.len(), &left[0]["name"]), (1, &json!("files")));
    assert_eq!(left[0]["is_past"], true);
    let now = keeps.computer.result(&["status"]);
    let problems = now["problems"].to_string();
    let notices = now["notices"].to_string();
    assert!(
        problems.contains("files") || notices.contains("files"),
        "the date asks for a look: {now}"
    );
    keeps.agrees();
}

#[test]
fn a_file_of_somebody_else_keeps_a_bucket_for_saves_past_its_date() {
    let keeps = Keeps::new();
    keeps.make("saves", &["--for", "saves", "--keep-for", "2d"]);
    let from = keeps.write("data/a", "text");
    keeps
        .computer
        .result(&["bucket", "copy", &from, "bucket:saves"]);
    let place = keeps.place("bucket", "saves");
    let cloud = keeps.computer.cloud();
    cloud.put_by_hand(&place, "thesis", "the only copy");
    cloud.pass_time(DAY * 3);
    let after = keeps.settles();
    let why = &after["settled"][0]["problem"];
    assert_eq!(why["cause"], "in-the-way", "{after}");
    assert!(why["message"].to_string().contains("thesis"), "{why}");
    // Nothing went, so the person gets at all of it.
    assert_eq!(keeps.files("saves"), ["a", "thesis"]);
    assert_eq!(keeps.open("bucket")[0]["state"], "ready");
    let to = keeps.here("back").to_str().expect("text").to_owned();
    keeps
        .computer
        .result(&["bucket", "copy", "bucket:saves/thesis", &to]);
    // A copy of anyrig's that somebody has changed since is theirs too.
    cloud.delete_file(&place, "thesis");
    cloud.put_by_hand(&place, "a", "mine");
    let after = keeps.settles();
    assert_eq!(after["settled"][0]["problem"]["cause"], "in-the-way");
    assert_eq!(keeps.files("saves"), ["a"]);
}

#[test]
fn a_bucket_with_files_goes_only_with_their_number() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    for name in ["a", "b", "c"] {
        cloud.put_by_hand(&place, name, "text");
    }
    let plan = keeps.computer.result(&["bucket", "rm", "one", "--dry-run"]);
    assert_eq!(
        (&plan["planned"], &plan["files"]),
        (&json!(true), &json!(3))
    );
    for words in [&[][..], &["--files", "2"]] {
        let rm = [&["bucket", "rm", "one", "--yes"], words].concat();
        keeps.computer.refused(&rm, Cause::InTheWay);
    }
    assert_eq!(keeps.files("one").len(), 3);
    keeps
        .computer
        .result(&["bucket", "rm", "one", "--files", "3"]);
    keeps.agrees();
}

/// The name of a bucket that is gone can belong to somebody else, so one that the account does not show is left alone.
#[test]
fn a_bucket_that_the_account_does_not_show_is_never_asked_to_be_deleted() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    cloud.hide_kept(&place);
    cloud.count();
    let (code, answer) = keeps.computer.json(&["bucket", "rm", "one"]);
    assert_eq!(code, i32::from(Cause::CannotTell.exit_code()), "{answer}");
    assert_eq!(cloud.calls(Operation::DeleteKept), 0);
    assert_eq!(cloud.kept_left(), [place]);
    // It goes on counting.
    let open = keeps.open("bucket");
    assert_eq!((open.len(), &open[0]["state"]), (1, &json!("ending")));
}

/// Deleted by a person in the provider's own console, or hanging there.
#[test]
fn it_counts_until_the_provider_says_that_it_is_gone() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let cloud = keeps.computer.cloud();
    cloud.make_trouble(Operation::DeleteKept, Trouble::Hangs);
    let (code, answer) = keeps.computer.json(&["bucket", "rm", "one"]);
    if code != 0 {
        assert_eq!(code, i32::from(Cause::CannotTell.exit_code()), "{answer}");
        assert_eq!(keeps.open("bucket").len(), 1);
    }
    cloud.finish_deletions();
    keeps.settles();
    assert_eq!(keeps.open("bucket").len(), 0);

    keeps.make("two", &[]);
    cloud.delete_in_console(&keeps.place("bucket", "two"));
    keeps.computer.cloud().pass_time(super::LATE);
    keeps.settles();
    keeps.agrees();
    assert_eq!(keeps.open("bucket").len(), 0);
}

#[test]
fn an_uninstall_refuses_while_something_is_kept_also_when_only_its_proof_is_left() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let id = keeps.open("bucket")[0]["id"]
        .as_str()
        .expect("an ID")
        .to_owned();
    for has_database in [true, false] {
        if !has_database {
            for name in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
                let _ = fs::remove_file(keeps.computer.home().join(name));
            }
        }
        for words in [&["uninstall"][..], &["uninstall", "--purge"]] {
            let why = keeps.computer.refused(words, Cause::ThingsKept);
            assert!(why["message"].to_string().contains(&id), "{why}");
        }
        let what = if has_database {
            "1 bucket, $0.50 a month"
        } else {
            "something that cannot be read here, at a cost that is not known"
        };
        for list in ["ps", "status"] {
            let said = keeps.computer.run(&[list]);
            let said = text(&said.stdout);
            assert!(said.contains(what), "{list}: {said}");
        }
    }
    // The proof alone is enough to delete it.
    keeps.computer.result(&["bucket", "rm", &id]);
    assert_eq!(keeps.computer.cloud().kept_left(), [] as [String; 0]);
    keeps.computer.result(&["uninstall"]);
}

#[test]
fn everything_on_the_account_names_what_is_kept() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let all = keeps.computer.result(&["ps", "--all"]);
    let seen = all["everything"].to_string();
    assert!(seen.contains(&place), "{all}");
    let said = keeps.computer.run(&["ps", "--all"]);
    let said = text(&said.stdout);
    assert!(!said.contains("Nothing that costs money"), "{said}");
}

/// A tag can be copied, so another thing with the same one makes nobody certain.
#[test]
fn a_thing_whose_tag_somebody_copied_is_deleted_by_its_own_id_only() {
    let keeps = Keeps::new();
    keeps.make("one", &[]);
    let place = keeps.place("bucket", "one");
    let cloud = keeps.computer.cloud();
    let theirs = cloud.copy_kept_tag(&place);
    keeps.computer.result(&["bucket", "rm", "one"]);
    let all = keeps.computer.result(&["ps", "--all"]);
    let seen = all["everything"].to_string();
    assert!(seen.contains(&theirs) && !seen.contains(&place), "{all}");
}
