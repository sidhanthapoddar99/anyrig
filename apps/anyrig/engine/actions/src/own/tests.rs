use std::{collections::BTreeMap, time::Duration};

use anyrig_access::{Stands, leave_run};
use anyrig_base::{clock::SystemClock, files, home::Home};
use anyrig_config::Config;
use anyrig_types::{
    own::OwnServer as FoundOut,
    record::{Body, Copy, CopyOutcome, Direction, EndedBy, RECORD_VERSION, Run},
};
use jiff::Timestamp;

use super::*;
use crate::{Providers, find};

const NONE: Providers = Providers {
    names: &[],
    title: |name| name,
    is_built: |_| false,
    is_tried: |_| false,
    open: |_, _, _, _| Err(Refusal::new(Cause::Unsupported, "No provider here", "None")),
    policy: |_| None,
    clock: |_| Box::new(SystemClock),
    answer: Duration::from_secs(1),
    wake: |_| {},
};

const CONFIG: &str = "[servers.homelab]\nssh = \"sid@192.0.2.1\"\n\n\
                      [servers.garage]\nssh = \"sid@192.0.2.2\"\n";

/// A home with two own servers in the file, of which only `homelab` is confirmed.
fn engine() -> (tempfile::TempDir, Engine, Record) {
    let dir = tempfile::tempdir().expect("a folder");
    let home = Home::at(&dir.path().join("home")).expect("a home");
    files::write_private(&home.config(), CONFIG.as_bytes()).expect("written");
    let config = Config::read(&home.config(), NONE.names).expect("a good file");
    let engine = Engine::open(NONE, home, config).expect("an engine");
    let now = Timestamp::now();
    let record = Record {
        version: RECORD_VERSION,
        id: RecordId::from_parts(1, [1; 10]),
        owner: engine.node.clone(),
        requester: engine.node.clone(),
        name: "homelab".to_owned(),
        description: String::new(),
        project: None,
        account: account(&engine, "homelab"),
        labels: BTreeMap::from([("run".to_owned(), "7".to_owned())]),
        created_at: now,
        changed_at: now,
        body: Body::OwnServer(FoundOut {
            host_key: "ssh-ed25519 AAAA".to_owned(),
            fingerprint: "SHA256:abc".to_owned(),
            confirmed_at: now,
            asked: None,
            checked: None,
            forgotten_at: None,
        }),
    };
    let written = engine.store.write(|write| write.put(&record));
    written.expect("written");
    (dir, engine, record)
}

#[test]
fn nothing_that_ends_or_extends_a_server_finds_an_own_one() {
    let (_dir, engine, record) = engine();
    for word in ["homelab", record.id.as_str(), "garage"] {
        let refusal = find::one(&engine, word).expect_err(word);
        assert_eq!(refusal.cause, Cause::Unsupported, "{word}");
    }
    let labels = BTreeMap::from([("run".to_owned(), "7".to_owned())]);
    let refusal = find::labelled(&engine, &labels).expect_err("none has it");
    assert_eq!(refusal.cause, Cause::NotFound);
}

#[test]
fn work_goes_only_to_an_own_server_that_was_confirmed_and_no_end_is_made_up_for_it() {
    let (_dir, engine, record) = engine();
    for word in ["homelab", record.id.as_str()] {
        let found = find::to_work_on(&engine, word).expect(word);
        assert_eq!(found.id, record.id);
    }
    assert_eq!(engine.host(&record).end(), Ok(None));
    let refusal = find::to_work_on(&engine, "garage").expect_err("not confirmed");
    assert_eq!(refusal.cause, Cause::NotConfirmed);
}

/// A yes in advance says nothing about the key, so a program has to name it.
#[test]
fn only_the_host_key_that_the_server_shows_confirms_it() {
    let (_dir, engine, _) = engine();
    let server = listed(&engine, "garage").expect("in the file");
    let seen = add::Seen::for_tests("garage", server, "SHA256:right");
    assert_eq!(seen.is_as_given(Some("SHA256:right")), Ok(()));
    for (given, cause) in [
        (None, Cause::NotConfirmed),
        (Some(""), Cause::HostKey),
        (Some("SHA256:wrong"), Cause::HostKey),
    ] {
        let refusal = seen.is_as_given(given).expect_err("refused");
        assert_eq!(refusal.cause, cause);
        assert!(refusal.message.contains("SHA256:right"));
    }
}

/// The ID of the old one still finds its record, and the entry with the same name belongs to the new one.
#[test]
fn a_server_that_was_forgotten_before_takes_no_entry_with_it() {
    let (_dir, engine, record) = engine();
    let mut old = Record {
        id: RecordId::from_parts(3, [3; 10]),
        ..record
    };
    if let Body::OwnServer(own) = &mut old.body {
        own.forgotten_at = Some(engine.now());
    }
    let written = engine.store.write(|write| write.put(&old));
    written.expect("written");
    let plan = crate::run(forget::plan(&engine, old.id.as_str(), false));
    assert_eq!(plan.expect_err("gone already").cause, Cause::NotFound);
}

#[test]
fn after_a_clean_no_command_goes_on_in_the_folder_of_an_older_project() {
    let (_dir, engine, record) = engine();
    let push = |at: u64, to: &str, cleaned_at| {
        let copy = Copy {
            server: record.id.clone(),
            direction: Direction::Push,
            from: "/here".to_owned(),
            to: to.to_owned(),
            files: None,
            bytes: None,
            outcome: Some(CopyOutcome::Whole),
            ended_at: Some(engine.now()),
            cleaned_at,
        };
        let second = i64::try_from(at).expect("a small number");
        let record = Record {
            id: RecordId::from_parts(at, [at.to_le_bytes()[0]; 10]),
            created_at: Timestamp::from_second(second).expect("a time"),
            body: Body::Copy(copy),
            ..record.clone()
        };
        let written = engine.store.write(|write| write.put(&record));
        written.expect("written");
    };
    let stands = || crate::run(engine.host(&record).stands()).expect("known");
    push(10, "/work/a", None);
    push(20, "/work/b", None);
    assert_eq!(stands(), Stands::In("/work/b".to_owned()));
    push(20, "/work/b", Some(engine.now()));
    assert!(matches!(stands(), Stands::AtWork(_)));
    push(30, "/work/c", None);
    assert_eq!(stands(), Stands::In("/work/c".to_owned()));
}

/// Nobody saw its end, so neither a time nor a cost may be made up from when somebody closed it.
#[test]
fn a_run_that_a_person_closes_has_an_end_that_nobody_saw() {
    let (_dir, engine, record) = engine();
    let run = Record {
        id: RecordId::from_parts(4, [4; 10]),
        body: Body::Run(Run::new(record.id.clone(), vec!["job".to_owned()])),
        ..record
    };
    let written = engine.store.write(|write| write.put(&run));
    written.expect("written");
    let close = || {
        let now = engine.now();
        leave_run(&engine.home, &engine.store, &engine.node, &run.id, now)
    };
    let Body::Run(closed) = close().expect("closed").body else {
        panic!("a run")
    };
    assert_eq!(closed.ended_by, Some(EndedBy::NotSeen));
    assert_eq!(close().expect_err("closed").cause, Cause::NotFound);
}
