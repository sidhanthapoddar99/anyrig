//! The pages that only look: what the accounts can rent, whether they are ready, and what stands on them.

use anyrig_actions::jobs::Search;
use anyrig_fake::{Operation, Trouble};
use crossterm::event::KeyCode::{BackTab, Down, End, Enter, Esc, Tab};

use super::bench::Bench;
use crate::app::work::Ask;

const SIZE: (u16, u16) = (120, 40);

fn asked(bench: &Bench, ask: &Ask) -> usize {
    bench.asked.iter().filter(|one| *one == ask).count()
}

#[test]
fn the_types_are_asked_for_once_and_found_by_name_and_by_need() {
    let mut bench = Bench::new(SIZE, "catalog/types");
    bench.fake.rent_more_types();
    // The first answer came before there were more.
    bench.a_while_later();
    bench.keys("r");
    assert_eq!(asked(&bench, &Ask::Types { again: false }), 1);
    assert_eq!(asked(&bench, &Ask::Types { again: true }), 1);
    for words in [
        "c7g.8xlarge",
        "64 GiB",
        "arm64",
        "$1.50/h",
        "A10G",
        "work: ",
    ] {
        bench.stage.shows(words);
    }
    bench.stage.shows("not known");
    bench.keys("/cpus=32,mem=64G,usd=2");
    bench.stage.shows("c7a.8xlarge");
    for words in ["t3.small", "g5.12xlarge", "z9.secret"] {
        assert!(!bench.stage.has(words), "{words}\n{}", bench.stage.text());
    }
    bench.key(Esc);
    bench.keys("/cpus=999");
    bench
        .stage
        .shows("No type is certain to have at least 999 CPUs");
    bench.keys("x");
    bench
        .stage
        .shows("This is no need yet: cpus is a whole number from 1");
    bench.key(Esc);
    bench.keys("/g5.x");
    bench.key(Enter);
    bench.key(Enter);
    bench.stage.shows("anyrig up --type g5.xlarge");
    // Coming back asks nobody again.
    bench.key(Tab);
    bench.key(BackTab);
    assert_eq!(asked(&bench, &Ask::Types { again: false }), 1);
    assert_eq!(asked(&bench, &Ask::Types { again: true }), 1);
    assert_eq!((bench.orders(), bench.fake.starts()), (0, 0));
}

#[test]
fn an_account_shows_whether_it_is_ready_and_what_is_missing() {
    let mut bench = Bench::new(SIZE, "accounts/cloud");
    bench.stage.shows(" ready ");
    bench.key(Enter);
    bench.stage.shows("Account ID");
    bench.stage.shows("May start       yes");
    bench.key(Esc);
    for _ in 0..2 {
        // One of the two accounts each time.
        let trouble = Trouble::LoginExpired;
        bench.fake.make_trouble(Operation::Account, trouble);
        bench.fake.make_trouble(Operation::MayStart, trouble);
    }
    bench.keys("r");
    bench.stage.shows("Can they start a server?");
    bench.stage.shows("To fix it: ");
    let text = bench.stage.text().replace("not ready", "");
    assert!(!text.contains(" ready "), "{text}");
}

#[test]
fn what_stands_on_the_accounts_can_be_seen_and_never_ended() {
    let mut bench = Bench::new(SIZE, "servers");
    bench.started("ours");
    let theirs = bench.fake.start_by_hand("theirs");
    bench.key(Tab);
    bench.key(Tab);
    bench.key(Tab);
    for words in [
        "This page only looks",
        "theirs",
        "not anyrig",
        "ours",
        "this computer",
    ] {
        bench.stage.shows(words);
    }
    let left = bench.fake.left().len();
    bench.keys("/theirs");
    bench.key(Enter);
    bench.keys("xe ");
    assert!(bench.stage.app.dialog.is_none());
    bench.key(Enter);
    bench.stage.shows(&theirs);
    bench.stage.shows("End it where it was started.");
    bench.keys("xe ");
    assert!(bench.stage.app.dialog.is_none());
    // Also not the one of this computer. That goes where all of it is known.
    bench.key(Esc);
    bench.key(Esc);
    bench.keys("/ours");
    bench.key(Enter);
    bench.keys("x");
    assert!(bench.stage.app.dialog.is_none());
    assert_eq!(bench.orders(), 0);
    assert_eq!(bench.fake.left().len(), left);
}

#[test]
fn an_old_answer_stays_beside_the_reason_why_there_is_no_new_one() {
    let mut bench = Bench::new(SIZE, "catalog/types");
    bench.stage.shows("t3.small");
    bench.stage.shows("work: 1 type in nowhere-1");
    bench.a_while_later();
    // Both accounts are asked, so both have it.
    bench.fake.make_trouble(Operation::Offers, Trouble::Offline);
    bench.fake.make_trouble(Operation::Offers, Trouble::Offline);
    bench.keys("r");
    bench.stage.shows("because its provider did not answer");
    let refused = bench.jobs.types(&Search {
        need: "cpus".to_owned(),
        ..Search::default()
    });
    refused.expect_err("no need");
}

#[test]
fn a_type_is_chosen_by_need_and_the_cheapest_one_is_taken() {
    let mut bench = Bench::new(SIZE, "servers/start");
    bench.fake.rent_more_types();
    bench.key(Down);
    bench.key(Enter);
    bench.stage.shows("2 CPUs");
    bench.keys("cpus=");
    bench.stage.shows("cpus is a whole number from 1");
    bench.key(Enter);
    assert!(bench.stage.app.dialog.is_some(), "a need is no type");
    bench.keys("32,mem=64G");
    bench.key(Enter);
    bench.stage.shows("c7g.8xlarge");
    bench.stage.shows("$1.50/h");
    assert_eq!(bench.orders(), 0);
}

#[test]
fn the_project_file_in_force_stands_on_the_form_and_goes_with_the_start() {
    let mut bench = Bench::with_a_project(
        SIZE,
        "servers/start",
        "name = \"loom\"\nproviders = [\"fake\"]\n[caps]\nday = 1\nhours = 3\n",
    );
    bench.stage.shows("Project file");
    bench.stage.shows("only fake");
    bench.fill("demo");
    bench
        .stage
        .shows("$0.28 of $1.00, last 24 hours, project loom");
    bench.key(End);
    bench.key(Enter);
    bench.stage.shows("anyrig.toml");
    // It changes while the person looks.
    bench.write_project("name = \"loom\"\nproviders = [\"fake\"]\n[caps]\nday = 9\n");
    bench.keys("y");
    assert_eq!(bench.fake.starts(), 0);
    bench
        .stage
        .shows("The project file changed since you saw it");
    bench.key(Esc);
    // The price stands there under the new file as soon as anybody sees it.
    bench.look();
    bench
        .stage
        .shows("$8.28 of $9.00, last 24 hours, project loom");
    bench.write_project("name = \"loom\"\nproviders = [\"fake\"]\nhost = \"x\"\n");
    bench.look();
    assert!(!bench.stage.has("project loom"), "{}", bench.stage.text());
    bench.stage.shows("`host`");
    bench.key(Esc);
    bench.keys("0");
    for _ in 0..3 {
        bench.key(Tab);
    }
    bench.stage.shows("The project file cannot be used");
    bench.stage.shows("`host`");
}

/// The words are the question on these two pages, so nobody is asked while they are typed.
#[test]
fn a_job_is_asked_about_once_its_words_are_whole() {
    let mut bench = Bench::new(SIZE, "catalog/choose");
    bench.fake.rent_more_types();
    let choices = |bench: &Bench| {
        let all = bench.asked.iter();
        all.filter(|ask| matches!(ask, Ask::Choose(_))).count()
    };
    bench.stage.shows("write what the job needs");
    bench.keys("/cpus=32,mem=64G 1h");
    assert_eq!(choices(&bench), 0);
    bench.key(Enter);
    assert_eq!(choices(&bench), 1);
    bench.stage.shows("c7g.8xlarge in");
    bench.stage.shows("Next best");
    assert_eq!((bench.orders(), bench.fake.starts()), (0, 0));
}
