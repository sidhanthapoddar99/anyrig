use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, thread};

use anyrig_base::{
    child::{self, Child},
    random,
};
use anyrig_types::{
    id::NodeId,
    money::Usd,
    record::{Body, RECORD_VERSION, Reservation},
    server::Account,
};

use super::*;

fn record(name: &str) -> Record {
    let now = Timestamp::now();
    let node = NodeId::from_key_hash(&[7; 32]);
    let id = random::record_id(now).expect("an ID");
    Record {
        version: RECORD_VERSION,
        id: id.clone(),
        owner: node.clone(),
        requester: node,
        name: name.to_owned(),
        description: String::new(),
        project: None,
        account: Account {
            provider: "fake".into(),
            profile: "test".into(),
            account_id: "1".into(),
        },
        labels: Default::default(),
        created_at: now,
        changed_at: now,
        body: Body::Reservation(Reservation {
            server: id,
            amount: Usd::from_micros(5),
            spent: None,
        }),
    }
}

fn home() -> (tempfile::TempDir, Home) {
    let dir = tempfile::tempdir().expect("a folder");
    let home = Home::at(&dir.path().join("home")).expect("a home");
    (dir, home)
}

/// Every record, or only the open ones, when none of them is damaged.
fn all_sound(store: &Store, only_open: bool) -> Vec<Record> {
    let records = store.list(only_open).expect("read");
    assert_eq!(records.damaged, []);
    records.sound
}

#[test]
fn keeps_a_record_and_closes_it() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let mut wanted = record("one");
    store.write(|change| change.put(&wanted)).expect("written");
    assert_eq!(
        store.get(&wanted.id).expect("read"),
        Some(Row::Sound(Box::new(wanted.clone())))
    );
    assert_eq!(store.list(true).expect("read").sound.len(), 1);

    let Body::Reservation(reservation) = &mut wanted.body else {
        unreachable!()
    };
    reservation.spent = Some(Usd::ZERO);
    store.write(|change| change.put(&wanted)).expect("written");
    assert_eq!(store.list(true).expect("read").sound, []);
    assert_eq!(store.list(false).expect("read").sound, [wanted]);
    for file in ["anyrig.db", "anyrig.db-wal", "anyrig.db-shm"] {
        let mode = fs::metadata(home.root().join(file))
            .expect(file)
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "{file}");
    }
}

#[test]
fn a_refused_change_leaves_nothing() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let result: Result<(), _> = store.write(|change| {
        change.put(&record("half"))?;
        Err(Refusal::internal("stop"))
    });
    assert!(result.is_err());
    assert_eq!(store.list(false).expect("read"), Records::default());
}

#[test]
fn many_programs_at_once_lose_nothing() {
    let (_dir, home) = home();
    thread::scope(|scope| {
        for writer in 0..6 {
            let home = &home;
            scope.spawn(move || {
                let store = Store::open(home).expect("a database");
                for n in 0..20 {
                    store
                        .write(|change| change.put(&record(&format!("{writer}-{n}"))))
                        .expect("written");
                }
            });
        }
    });
    let store = Store::open(&home).expect("a database");
    assert_eq!(all_sound(&store, false).len(), 120);
}

#[test]
fn child_writes_two_records() {
    if !child::is_child() {
        return;
    }
    let home = Home::at(&PathBuf::from(env::var_os("TEST_HOME").expect("a home"))).expect("a home");
    let store = Store::open(&home).expect("a database");
    store
        .write(|change| {
            change.put(&record("first"))?;
            change.put(&record("second"))
        })
        .expect("written");
}

#[test]
fn a_kill_in_the_middle_of_a_write_leaves_the_old_records() {
    let (dir, home) = home();
    let store = Store::open(&home).expect("a database");
    store
        .write(|change| change.put(&record("old")))
        .expect("written");
    let vars = [("TEST_HOME", home.root().as_os_str())];
    Child::start(
        "tests::child_writes_two_records",
        "store.commit",
        dir.path(),
        &vars,
    )
    .kill();
    let left = all_sound(&store, false);
    assert_eq!(
        left.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["old"]
    );
    // Nothing is left locked behind the dead program.
    assert!(
        Child::start(
            "tests::child_writes_two_records",
            "store.commit",
            dir.path(),
            &vars
        )
        .go()
    );
    assert_eq!(store.list(false).expect("read").sound.len(), 3);
}

#[test]
fn a_damaged_record_is_reported_and_stops_spending() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let (good, bad) = (record("good"), record("bad"));
    store
        .write(|change| {
            change.put(&good)?;
            change.put(&bad)
        })
        .expect("written");
    store
        .connection
        .execute(
            "UPDATE records SET body = '{\"version\":1' WHERE id = ?1",
            [bad.id.as_str()],
        )
        .expect("damaged");
    assert!(matches!(
        store.get(&good.id).expect("read"),
        Some(Row::Sound(_))
    ));
    let Some(Row::Damaged(damaged)) = store.get(&bad.id).expect("read") else {
        panic!("it is damaged")
    };
    assert_eq!(damaged.account, bad.account);
    assert_eq!(damaged.kind, "reservation");
    assert_eq!(
        damaged.changed_at.as_millisecond(),
        bad.changed_at.as_millisecond()
    );
    assert!(!damaged.is_newer && damaged.may_hold_a_cost() && !damaged.may_be_a_server());
    assert_eq!(store.list(true).expect("read").damaged.len(), 1);
    store
        .write(|change| change.close_damaged(&bad.id, Timestamp::now()))
        .expect("closed");
    assert_eq!(all_sound(&store, true).len(), 1);
}

/// No provider bills it, so it must not keep a person from starting a rented one.
#[test]
fn a_damaged_record_of_an_own_server_stops_no_spending() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let bad = record("homelab");
    store.write(|change| change.put(&bad)).expect("written");
    store
        .connection
        .execute(
            "UPDATE records SET kind = 'own-server', body = '{' WHERE id = ?1",
            [bad.id.as_str()],
        )
        .expect("damaged");
    let Some(Row::Damaged(damaged)) = store.get(&bad.id).expect("read") else {
        panic!("it is damaged")
    };
    assert!(!damaged.may_hold_a_cost() && !damaged.may_be_a_server());
    assert!(damaged.is_an_own_server() && damaged.is_about_an_own_server());
}

#[test]
fn bytes_that_are_no_text_damage_only_their_own_record() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let (good, bad) = (record("good"), record("bad"));
    store
        .write(|change| {
            change.put(&good)?;
            change.put(&bad)
        })
        .expect("written");
    let text = "CAST(x'41FF42' AS TEXT)";
    for column in ["body", "kind", "profile", "owner", "provider_id"] {
        store
            .connection
            .execute(
                &format!("UPDATE records SET {column} = {text} WHERE id = ?1"),
                [bad.id.as_str()],
            )
            .expect("damaged");
        let records = store.list(false).expect("the rest can be read");
        assert_eq!(records.sound, std::slice::from_ref(&good), "{column}");
        assert_eq!(records.damaged.len(), 1);
        let one = store.get(&bad.id).expect("read");
        assert!(matches!(one, Some(Row::Damaged(_))));
    }
    let damaged = &store.list(false).expect("read").damaged[0];
    assert_eq!(damaged.account.profile, "A\u{fffd}B");
    assert!(damaged.may_be_a_server(), "its kind cannot be read");
}

const NEXT: &str = "ALTER TABLE records ADD COLUMN note TEXT;";

#[test]
fn a_change_of_shape_keeps_the_records_and_a_copy() {
    let (_dir, home) = home();
    let old = record("old");
    Store::open(&home)
        .expect("a database")
        .write(|change| change.put(&old))
        .expect("written");
    let steps = [migrate::STEPS, &[NEXT]].concat();
    for _ in 0..2 {
        let store = Store::open_with(&home, &steps).expect("the new shape");
        assert_eq!(
            store.list(false).expect("read").sound,
            std::slice::from_ref(&old)
        );
    }
    let copy = home
        .backups()
        .join(format!("anyrig-version-{}.db", migrate::STEPS.len()));
    assert_eq!(
        fs::metadata(&copy).expect("a copy").permissions().mode() & 0o777,
        0o600
    );
    let count: i64 = Connection::open(copy)
        .and_then(|copy| copy.query_row("SELECT count(*) FROM records", [], |row| row.get(0)))
        .expect("the copy opens");
    assert_eq!(count, 1);

    let refusal = Store::open(&home).map(|_| ()).expect_err("an older anyrig");
    assert_eq!(refusal.cause, Cause::DatabaseNewer);
}

/// It begins at the shape right before each of these tables. The steps are found by what they make, because no home but
/// those of tests exists so far: until the first release a step that was only a place may still be filled and all of them
/// may be numbered anew. One that ran such a place while it was empty is made anew, and nothing here promises more.
#[test]
fn a_database_from_before_the_bills_keeps_its_records_and_can_hold_a_bill() {
    let holds = |table: &str| {
        let made = format!("CREATE TABLE {table} ");
        let step = migrate::STEPS.iter().position(|step| step.contains(&made));
        step.unwrap_or_else(|| panic!("no step makes {table}"))
    };
    // Where the first step makes all of them there is no shape before it.
    let steps = ["samples", "looks", "bill_reads"].map(holds);
    for before in steps.into_iter().filter(|before| *before > 0) {
        let (_dir, home) = home();
        let old = record("old");
        let store = Store::open_with(&home, &migrate::STEPS[..before]).expect("the old shape");
        store.write(|change| change.put(&old)).expect("written");
        drop(store);
        let store = Store::open(&home).expect("the new shape");
        assert_eq!(all_sound(&store, false), [old], "from step {before}");
        let copy = home.backups().join(format!("anyrig-version-{before}.db"));
        assert!(copy.exists(), "from step {before}");
        let of = money::Of {
            provider: "fake",
            profile: "test",
            account_id: "1",
        };
        assert_eq!(store.newest_bill(of, "2026-01").expect("read"), None);
        let bill = money::KeptBill {
            month: "2026-01".to_owned(),
            zone: "UTC".to_owned(),
            read_at: Timestamp::UNIX_EPOCH,
            counted_until: None,
            is_final: false,
            tags: money::KeptTags::Seen,
            lines: Vec::new(),
        };
        store
            .write(|change| change.keep_bill(of, &bill))
            .expect("kept");
        assert_eq!(store.newest_bill(of, "2026-01").expect("read"), Some(bill));
    }
}

/// It would take the person's own servers for damaged records of rented ones, and spend nothing more.
#[test]
fn an_anyrig_from_before_own_servers_refuses_the_database_as_a_whole() {
    const BEFORE: usize = 9;
    let (_dir, home) = home();
    let old = record("old");
    let before = || Store::open_with(&home, &migrate::STEPS[..BEFORE]);
    let store = before().expect("the shape from before");
    store.write(|change| change.put(&old)).expect("written");
    drop(store);
    let store = Store::open(&home).expect("a database");
    assert_eq!(store.list(false).expect("read").sound, [old]);
    let copy = format!("anyrig-version-{BEFORE}.db");
    assert!(home.backups().join(copy).exists());
    let refusal = before().map(|_| ()).expect_err("an older anyrig");
    assert_eq!(refusal.cause, Cause::DatabaseNewer);
}

#[test]
fn a_failed_change_of_shape_changes_nothing() {
    let (_dir, home) = home();
    let old = record("old");
    Store::open(&home)
        .expect("a database")
        .write(|change| change.put(&old))
        .expect("written");
    let steps = [
        migrate::STEPS,
        &["ALTER TABLE records ADD COLUMN note TEXT; SELECT nothing FROM nowhere;"],
    ]
    .concat();
    assert_eq!(
        Store::open_with(&home, &steps)
            .map(|_| ())
            .expect_err("a wrong step")
            .cause,
        Cause::Database
    );
    assert_eq!(
        Store::open(&home)
            .expect("still version 1")
            .list(false)
            .expect("read")
            .sound,
        [old]
    );
}

#[test]
fn a_file_that_is_no_database_is_refused() {
    let (_dir, home) = home();
    files::write_private(&home.database(), &[b'x'; 5000]).expect("written");
    assert_eq!(
        Store::open(&home)
            .map(|_| ())
            .expect_err("no database")
            .cause,
        Cause::Database
    );
}

/// The yes for one folder is none for another one, and none for another provider.
#[test]
fn a_yes_holds_for_one_folder_and_one_provider() {
    let (_dir, home) = home();
    let store = Store::open(&home).expect("a database");
    let may = |folder: &str, provider: &str| {
        store
            .may_go_to_strangers(folder, provider)
            .expect("an answer")
    };
    assert!(!may("/work/web", "one"));
    for _ in 0..2 {
        store
            .let_go_to_strangers("/work/web", "one", Timestamp::now())
            .expect("kept");
    }
    assert!(may("/work/web", "one"));
    assert!(!may("/work/web", "two") && !may("/work", "one") && !may("/work/web/x", "one"));
}
