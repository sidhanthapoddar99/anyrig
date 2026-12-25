//! A server that is a Mac, as far as a computer with Linux can play one: no `/proc`, no `setsid`, and `uname`,
//! `sysctl` and `sw_vers` answer as on a Mac. Its other programs are those of this computer.

use anyrig_access::{Checkup, Remains};
use anyrig_fake::Setup;
use anyrig_types::{own::Reach, record::EndedBy};

use crate::{
    copies::{Copies, tree, until},
    limits::LONG,
    rig::{Rig, ServerClock},
};

async fn a_mac() -> Rig {
    let rig = Rig::new().await;
    let setup = Setup {
        is_a_mac: true,
        ..Setup::default()
    };
    rig.doors.set_up(0, &setup);
    rig
}

#[tokio::test]
async fn it_says_what_it_is_and_works() {
    let rig = a_mac().await;
    let Checkup { asked, checked, .. } = rig.host().check().await.expect("asked");
    let checked = checked.expect("it answers");
    assert_eq!(asked.reach, Reach::Reachable);
    assert_eq!(checked.system.as_deref(), Some("macOS 15.1"));
    assert_eq!(checked.specs.text(), "8 CPUs, 16 GiB, GPU not known, arm64");
    assert_eq!(
        (checked.load_percent, checked.free_memory_mib),
        (Some(152), None)
    );
    assert_eq!(
        checked.tools_missing,
        Some(vec![]),
        "nobody misses setsid there"
    );
    let words = ["sh", "-c", "echo out; echo err >&2; exit 9"];
    assert_eq!(
        rig.run(&words).await,
        (9, "out\n".to_owned(), "err\n".to_owned())
    );
    let kernel = rig.run(&["uname", "-s"]).await.1;
    assert_eq!(kernel, "Darwin\n");
}

#[tokio::test]
async fn files_go_there_and_back() {
    let copies = Copies::new().await;
    let setup = Setup {
        is_a_mac: true,
        ..Setup::default()
    };
    copies.rig.doors.set_up(0, &setup);
    copies.write(&[("a", "one"), ("b/c", "one"), ("gone", "one")]);
    copies.push().await.expect("pushed");
    copies.write(&[("a", "two"), ("b/c", "two"), ("new", "two")]);
    std::fs::remove_file(copies.here("app/gone")).expect("removed");
    copies.push().await.expect("pushed");
    copies.assert_the_new_one_stands("on a Mac");
    copies.pull(".", "back").await.expect("pulled");
    assert_eq!(tree(&copies.here("back")), tree(&copies.here("app")));
}

/// Only the group of a command is known there, so nobody may say that all of it is gone.
#[tokio::test]
async fn a_lost_command_is_ended_and_nobody_says_that_nothing_is_left() {
    let rig = a_mac().await;
    let run = rig.lose("sleep 300 & echo up; sleep 300", None).await;
    let looked = rig.host().look_at_run(&run).await.expect("asked");
    assert!(matches!(looked.remains, Remains::These(_)), "{looked:?}");
    let stopped = rig.host().stop_run(&run).await.expect("asked");
    let Remains::NotKnown(why) = &stopped.remains else {
        panic!("{stopped:?}");
    };
    assert!(why.contains("such as a Mac"), "{why}");
    let (record, its) = rig.run_called(&run);
    assert!(record.is_open() && its.ended_by.is_none());
    let its = rig.doors.commands();
    assert_eq!(its, [0; 0], "all of it is gone all the same");
}

#[tokio::test]
async fn a_limit_ends_a_command_there_too() {
    let rig = a_mac().await;
    // The programs of a Mac that differ from those of this computer come first.
    let clock = ServerClock::new(&rig.doors.programs().with_file_name("harmless"));
    let run = rig.lose("sleep 300 & echo up; sleep 300", Some(LONG)).await;
    assert!(!rig.doors.commands().is_empty(), "not before its limit");
    clock.put_forward(LONG);
    until("its end", || rig.doors.commands().is_empty()).await;
    assert!(rig.run_called(&run).0.is_open());
    rig.host().leave_lost_runs().expect("closed");
    let (record, its) = rig.run_called(&run);
    assert_eq!(
        (record.is_open(), its.ended_by),
        (false, Some(EndedBy::NotSeen))
    );
}

#[tokio::test]
async fn a_folder_of_a_push_is_cleaned_there() {
    let copies = Copies::new().await;
    let setup = Setup {
        is_a_mac: true,
        ..Setup::default()
    };
    copies.rig.doors.set_up(0, &setup);
    copies.write(&[("a", "one")]);
    copies.push().await.expect("pushed");
    let host = copies.rig.host();
    let mut folders = host.folders(&[]).await.expect("asked");
    let folder = folders.pop().expect("one");
    assert_eq!(
        (folder.name.as_str(), folder.stays, folders.len()),
        ("app", None, 0)
    );
    let cleaned = host.clean(&folder).await.expect("asked");
    assert!(cleaned.problem.is_none(), "{cleaned:?}");
    assert!(!copies.there("work/app").exists());
    copies.run(None).await.expect("it runs in the work folder");
}
