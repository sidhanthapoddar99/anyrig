//! In which folder a command runs.

use std::fs;

use anyrig_access::{Ends, Stands, Target};
use anyrig_base::{lock::Lock, random, stop::Asked};
use anyrig_types::{
    cause::{Cause, Refusal},
    record::{Body, CopyOutcome, Record},
};

use super::{Copies, assert_cause, names, text, write};

impl Copies {
    /// Where a command says that it runs, below the home there. The record has to say the same.
    async fn runs_in(&self, folder: Option<&str>) -> Result<String, Refusal> {
        let (ends, asked) = (Ends::default(), Asked::default());
        let ran = self
            .rig
            .run_with(&["pwd", "-P"], folder, ends, &asked)
            .await?;
        let printed = text(&ran.stdout);
        let Body::Run(run) = ran.record.body else {
            panic!("a run");
        };
        let home = self.there("").display().to_string();
        let below = |path: &str| match format!("{}/", path.trim_end()).strip_prefix(&home) {
            Some(below) => below.trim_end_matches('/').to_owned(),
            None => path.trim_end().to_owned(),
        };
        if let Some(folder) = run.folder.filter(|folder| folder.starts_with('/')) {
            assert!(
                below(&folder).starts_with(&below(&printed)),
                "{folder}: {printed}"
            );
        }
        Ok(below(&printed))
    }

    fn change_the_last(&self, change: impl FnOnce(&mut Record)) {
        let mut record = self.records().pop().expect("a copy").0;
        change(&mut record);
        self.rig
            .store
            .write(|write| write.put(&record))
            .expect("written");
    }
}

fn to(folder: &str) -> Target<'_> {
    Target {
        folder: Some(folder.as_ref()),
        overwrites: false,
    }
}

#[tokio::test]
async fn a_command_runs_in_the_folder_of_the_last_push() {
    let copies = Copies::new().await;
    copies.write(&[("sub/a", "one")]);
    fs::create_dir_all(copies.there("sub")).expect("made");
    // Nothing was pushed, so it runs where a login begins, and on an own server in the folder of this computer.
    let work = format!("~/work/{}", copies.rig.node);
    let (stands, folder) = if crate::IS_OWN {
        (Stands::AtWork(work.clone()), Some(work))
    } else {
        (Stands::InTheHome, None)
    };
    let host = copies.rig.host();
    assert_eq!(host.stands().await.expect("it is known"), stands);
    copies.runs_in(None).await.expect("it ran");
    assert_eq!(copies.rig.runs()[0].1.folder, folder);
    copies.push().await.expect("pushed");
    assert_eq!(copies.runs_in(None).await.expect("it ran"), copies.app());
    assert_eq!(
        copies.runs_in(Some("sub")).await.expect("it ran"),
        format!("{}/sub", copies.app())
    );
    assert_eq!(copies.runs_in(Some("~/sub")).await.expect("it ran"), "sub");
    assert_eq!(copies.runs_in(Some("~")).await.expect("it ran"), "");
    assert_eq!(copies.runs_in(Some("/")).await.expect("it ran"), "/");
    assert_cause(copies.runs_in(Some("no")).await, Cause::NoFolder);
    copies.push_to(to("other place")).await.expect("pushed");
    assert_eq!(copies.runs_in(None).await.expect("it ran"), "other place");
    // A pull changes nothing about that.
    copies.pull("sub", "back").await.expect("pulled");
    assert_eq!(names(&copies.here("back")), ["a"]);
    assert_eq!(copies.runs_in(None).await.expect("it ran"), "other place");

    fs::remove_dir_all(copies.there("other place")).expect("removed");
    let refusal = assert_cause(copies.runs_in(None).await, Cause::NoFolder);
    assert!(refusal.fix.contains("--cwd"), "{refusal:?}");
}

/// Nothing falls back to the home after a push was tried.
#[tokio::test]
async fn a_push_that_broke_off_stops_commands() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.program("tar", "exit 2");
    assert_cause(copies.push().await, Cause::CopyBroken);
    for _ in 0..2 {
        let refusal = assert_cause(copies.runs_in(None).await, Cause::CopyBroken);
        assert!(refusal.fix.contains("anyrig push demo"), "{refusal:?}");
    }
    assert_cause(copies.rig.host().stands().await, Cause::CopyBroken);
    assert_eq!(copies.rig.runs().len(), 0);
    assert_eq!(copies.runs_in(Some("~")).await.expect("it was named"), "");
    copies.no_program("tar");
    copies.push().await.expect("pushed");
    assert_eq!(copies.runs_in(None).await.expect("it ran"), copies.app());
}

/// The anyrig that copied died, so its record stands open. The server knows what became of it.
#[tokio::test]
async fn a_push_that_nobody_saw_end_is_asked_for() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.push().await.expect("pushed");
    let open = |record: &mut Record| {
        if let Body::Copy(copy) = &mut record.body {
            (copy.outcome, copy.ended_at) = (None, None);
        }
    };
    copies.change_the_last(open);
    let whole = Some(CopyOutcome::Whole);
    assert_eq!(
        copies.runs_in(None).await.expect("it is whole"),
        copies.app()
    );
    assert_eq!(copies.outcomes(), [whole]);

    // One of which nothing has arrived.
    copies.change_the_last(|record| {
        open(record);
        let at = record.created_at + jiff::SignedDuration::from_secs(1);
        record.id = random::record_id(at).expect("an ID");
        (record.created_at, record.changed_at) = (at, at);
    });
    let id = copies.records().pop().expect("a copy").0.id;
    // While its anyrig is at work, the copy before is the one that counts.
    let lock = Lock::try_take(&copies.rig.home.lock(id.as_str()))
        .expect("opened")
        .expect("free");
    assert_eq!(
        copies.runs_in(None).await.expect("the one before"),
        copies.app()
    );
    drop(lock);
    assert_cause(copies.runs_in(None).await, Cause::CopyBroken);
    assert_eq!(copies.outcomes(), [whole, Some(CopyOutcome::BrokenOff)]);
}

#[tokio::test]
async fn the_first_push_is_waited_for() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.push().await.expect("pushed");
    copies.change_the_last(|record| {
        if let Body::Copy(copy) = &mut record.body {
            (copy.outcome, copy.ended_at) = (None, None);
        }
    });
    let id = copies.records().pop().expect("a copy").0.id;
    let _lock = Lock::try_take(&copies.rig.home.lock(id.as_str()))
        .expect("opened")
        .expect("free");
    let refusal = assert_cause(copies.runs_in(None).await, Cause::Busy);
    assert!(refusal.fix.contains("--cwd"), "{refusal:?}");
}

/// It may be the last push, and then every folder would be a guess.
#[tokio::test]
async fn a_record_that_cannot_be_read_stops_commands() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    write(&copies.there("home file"), "x");
    copies.push().await.expect("pushed");
    copies.change_the_last(|record| record.version = 99);
    assert_cause(copies.runs_in(None).await, Cause::RecordDamaged);
    assert_eq!(copies.runs_in(Some("~")).await.expect("it was named"), "");
    copies
        .rig
        .fake
        .pass_time(jiff::SignedDuration::from_secs(5));
    copies.push().await.expect("pushed");
    let stands = copies
        .rig
        .host()
        .stands()
        .await
        .expect("the last one can be read");
    assert_eq!(
        stands,
        Stands::In(copies.there("work/app").display().to_string())
    );
    // The one before can be read, and it is not the last.
    copies.change_the_last(|record| {
        record.id = random::record_id(record.created_at).expect("an ID");
        record.changed_at = record.created_at + jiff::SignedDuration::from_secs(1);
        record.version = 99;
    });
    assert_cause(copies.runs_in(None).await, Cause::RecordDamaged);
}
