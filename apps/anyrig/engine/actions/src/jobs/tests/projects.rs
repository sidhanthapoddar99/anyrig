//! What a project file in force makes of a start.

use super::*;
use crate::start::Rental;

const FILE: &str = "name = \"loom\"\nproviders = [\"fake\"]\nregion = \"nowhere-1\"\n\n[caps]\nday = 1\nhours \
                    = 2\n\n[labels]\nteam = \"red\"\n";

impl Rig {
    /// Writes the project file, and gives its path.
    pub(super) fn project(&self, text: &str) -> String {
        let file = self
            .home
            .root()
            .with_file_name("project")
            .join("anyrig.toml");
        std::fs::write(&file, text).expect("written");
        file.canonicalize()
            .expect("it is there")
            .display()
            .to_string()
    }

    /// The refusal of a start that never began, and the field that it is about.
    fn refused(&self, form: &Form) -> (Cause, Option<Field>, String) {
        let wrong = self.jobs.quote_start(form).expect_err("refused");
        let began = self.jobs.start("r", form, TWO_HOURS, None);
        assert!(began.is_err(), "the start itself follows the same rule");
        assert_eq!(self.fake.starts(), 0);
        (wrong.refusal.cause, wrong.field, wrong.refusal.message)
    }
}

#[test]
fn it_fills_in_what_nobody_said_and_its_cap_counts() {
    let rig = Rig::new(DAY);
    let path = rig.project(FILE);
    let form = Form {
        time: String::new(),
        labels: "run=7".to_owned(),
        ..named("demo")
    };
    let quote = rig.jobs.quote_start(&form).expect("a quote");
    // Two hours and not the four that the config gives.
    assert_eq!(quote.most, TWO_HOURS);
    let Rental::One(plan) = &quote.plan else {
        panic!("one server was asked for");
    };
    assert_eq!(plan.project.as_deref(), Some("loom"));
    assert_eq!(plan.project_file.as_deref(), Some(path.as_str()));
    let labels: Vec<_> = plan
        .labels
        .iter()
        .map(|(name, its)| format!("{name}={its}"))
        .collect();
    assert_eq!(labels, ["run=7", "team=red"]);
    assert_eq!(
        plan.caps.last().expect("its cap").project.as_deref(),
        Some("loom")
    );
    assert!(
        quote
            .all
            .iter()
            .any(|fact| fact.name == "Project file" && fact.value == path)
    );

    let seen = quote.project.clone();
    rig.jobs
        .start("k", &form, quote.most, seen)
        .expect("it begins");
    let done = rig.result("k");
    assert_eq!(done.state, State::Done, "{done:?}");
    let record = rig.record(&done.servers[0]);
    assert_eq!(record.project.as_deref(), Some("loom"));
    assert_eq!(record.labels["team"], "red");
    assert_eq!(
        rig.fake.held()[0].project.as_deref(),
        Some("loom"),
        "its tag"
    );
    // $1 a day has no room for a second one, and the person's own ten dollars do not help.
    let full = rig.jobs.quote_start(&form).expect_err("no room");
    assert_eq!(full.refusal.cause, Cause::CapReached);
    assert!(
        full.refusal.message.contains("for project loom"),
        "{full:?}"
    );
}

#[test]
fn it_only_ever_allows_less() {
    let rig = Rig::new(DAY);
    rig.project(FILE);
    let with = |change: fn(&mut Form)| {
        let mut form = named("demo");
        change(&mut form);
        rig.refused(&form)
    };
    for (change, cause, field, says) in [
        (
            (|form| form.region = "nowhere-2".to_owned()) as fn(&mut Form),
            Cause::Project,
            Field::Region,
            "allows only the region nowhere-1",
        ),
        (
            |form| form.project = "other".to_owned(),
            Cause::Project,
            Field::Project,
            "belongs to loom",
        ),
        (
            |form| form.labels = "team=blue".to_owned(),
            Cause::Project,
            Field::Labels,
            "sets the label team to red",
        ),
        (
            |form| form.time = "3h".to_owned(),
            Cause::CapReached,
            Field::Time,
            "allows at most 2 hours",
        ),
    ] {
        let (its, at, message) = with(change);
        assert_eq!((its, at), (cause, Some(field)), "{message}");
        assert!(message.contains(says), "{message}");
    }
    for (text, says) in [
        ("name = \"loom\"\n", "allows no provider"),
        ("name = \"loom\"\nproviders = []\n", "allows no provider"),
        ("name = \"loom\"\naccount = \"work\"\n", "may not stand"),
        ("name = ", "anyrig.toml:1"),
    ] {
        rig.project(text);
        let (cause, _, message) = rig.refused(&named("demo"));
        assert_eq!(cause, Cause::Project, "{message}");
        assert!(message.contains(says), "{message}");
    }
}

#[test]
fn a_file_that_changes_between_the_price_and_the_start_is_refused() {
    let rig = Rig::new(DAY);
    let form = named("demo");
    let start = |seen: &super::super::StartQuote| {
        let began = rig.jobs.start("k", &form, seen.most, seen.project.clone());
        let wrong = began.expect_err("another file");
        assert_eq!(wrong.refusal.cause, Cause::Project);
        wrong.refusal.message
    };
    let without = rig.jobs.quote_start(&form).expect("a quote");
    rig.project(FILE);
    assert!(start(&without).contains("that you have not seen"));
    let with = rig.jobs.quote_start(&form).expect("a quote");
    let path = rig.project(&FILE.replace("team = \"red\"", "team = \"blue\""));
    assert!(start(&with).contains("changed since you saw it"));
    std::fs::remove_file(path).expect("removed");
    assert!(start(&with).contains("is gone"));
    assert_eq!(rig.fake.starts(), 0);
}

/// A server that runs is never out of reach because of a file that came with a project.
#[test]
fn a_broken_file_never_stands_in_the_way_of_an_end() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    rig.project("host = \"example.com\"\n");
    let longer = rig
        .jobs
        .quote_extension(&id, "1h")
        .expect_err("nobody can tell");
    assert_eq!(longer.refusal.cause, Cause::Project);
    rig.jobs.accounts().expect("a look");
    rig.jobs.everything().expect("a look");
    let ids = [id];
    let quote = rig.jobs.quote_end(&ids).expect("a quote");
    rig.jobs.end("e", &ids, &quote.word).expect("it begins");
    assert_eq!(rig.result("e").state, State::Done);
}
