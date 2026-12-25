//! What a job leaves in a bucket: it is known here, it comes back by hand, and nothing that somebody else wrote there is
//! taken for it.

use std::fs;

use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::{Value, json};

use super::{Alone, GOES_ON};
use crate::computer::{CONFIG, text, wait, write_config};

const SAVES: [&str; 4] = ["--save", "work", "--save-to", "saves"];

/// A job that was stopped after this many saves, with its server gone. It did not end well, so its saves stay.
fn left(saves: u64) -> (Alone, String, String) {
    let alone = Alone::new();
    let bucket = alone.bucket("saves");
    let id = alone.start(&[&SAVES[..], &["--end"]].concat());
    for number in 1..=saves {
        alone.saves(&id, number);
    }
    alone.computer.result(&["jobs", "stop", &id]);
    alone.is_over();
    (alone, id, bucket)
}

#[test]
fn a_save_comes_back_by_hand_long_after_its_server_is_gone() {
    let (alone, id, _) = left(3);
    let listed = alone.computer.result(&["jobs", "saves", &id]);
    let numbers = listed["saves"].as_array().expect("a list").iter();
    let numbers: Vec<_> = numbers.map(|one| one["number"].clone()).collect();
    assert_eq!(numbers, [json!(3), json!(2)], "two take turns: {listed}");
    assert_ne!(listed["kept_until"], Value::Null);

    let fetched = alone.computer.result(&["jobs", "fetch", &id]);
    assert_eq!(fetched["number"], 3, "{fetched}");
    let to = alone.computer.work().join(format!("{id}-saved"));
    assert_eq!(fetched["to"], json!(to));
    assert_eq!(fs::read_to_string(to.join("work")).expect("read"), "1\n");
    // The same name is taken now, and nothing is written over.
    alone
        .computer
        .refused(&["jobs", "fetch", &id], Cause::InTheWay);
    let old = ["jobs", "fetch", &id, "--number", "2", "--into", "old"];
    assert_eq!(alone.computer.result(&old)["number"], 2);
    let none = ["jobs", "fetch", &id, "--number", "1", "--into", "none"];
    alone.computer.refused(&none, Cause::NotFound);
    let results = ["jobs", "fetch", &id, "--results", "--into", "none"];
    alone.computer.refused(&results, Cause::NotFound);
    assert!(!alone.computer.work().join("none").exists());

    let deleted = alone.computer.result(&["jobs", "delete-saves", &id]);
    assert_eq!(deleted["saves"], json!([]));
    alone
        .computer
        .refused(&["jobs", "fetch", &id, "--into", "none"], Cause::NotFound);
}

/// Whoever can write into the bucket decides what is in it. What does not fit the mark never comes here.
#[test]
fn a_save_that_somebody_changed_is_refused_and_nothing_of_it_stays() {
    let (alone, id, bucket) = left(1);
    let cloud = alone.computer.cloud();
    let files = alone.files(&bucket);
    let piece = files
        .iter()
        .find(|key| key.ends_with("/a/0001"))
        .expect("a piece");
    let mark = files
        .iter()
        .find(|key| key.ends_with("/a/whole"))
        .expect("a mark");
    cloud.put_by_hand(&bucket, piece, "something else");
    let fetch = ["jobs", "fetch", &id, "--into", "new"];
    alone.computer.refused(&fetch, Cause::CopyBroken);
    cloud.put_by_hand(&bucket, mark, "anyrig-save 1\npiece ../../x 9\nend\n");
    alone.computer.refused(&fetch, Cause::CopyBroken);
    let here = fs::read_dir(alone.computer.work()).expect("read");
    let here: Vec<_> = here.flatten().map(|one| one.file_name()).collect();
    assert_eq!(here, ["anyrig.toml"]);
}

#[test]
fn a_fetch_that_is_killed_leaves_nothing_in_the_way_of_the_next_one() {
    for step in ["keep.copy-fetched", "job.save-fetched"] {
        let (alone, id, _) = left(1);
        let fetch = ["jobs", "fetch", &id, "--into", "new"];
        drop(alone.computer.until(step, &fetch));
        assert!(!alone.computer.work().join("new").exists(), "{step}");
        alone.computer.result(&fetch);
        let here = fs::read_dir(alone.computer.work()).expect("read");
        assert_eq!(here.count(), 2, "{step}: only that and the project file");
    }
}

/// The computer was closed, the job ended, and its server is gone too. The bucket knows all of it, also the code.
#[test]
fn the_results_and_the_code_are_there_although_nobody_saw_the_end() {
    let alone = Alone::new();
    let bucket = alone.bucket("results");
    let more = ["--results-to", "results", "--pull", "work"];
    let id = alone.start(&[&more[..], &["--capacity", "spot", "--end"]].concat());
    alone.lets_it_end();
    wait("its results", || {
        let files = alone.computer.cloud().files_in(&bucket);
        let mark = files.iter().find(|one| one.0.ends_with("/r/whole"))?;
        // It begins with a short one that names no piece.
        mark.1.ends_with(b"end\n").then_some(())
    });
    alone.takes_back();
    let (code, ended) = alone.waits(&id);
    assert_eq!(code, 3, "{ended}");
    let into = alone.computer.dir.path().join("got");
    let into = into.to_str().expect("text");
    alone
        .computer
        .result(&["jobs", "fetch", &id, "--results", "--into", into]);
    let read = |path: &str| fs::read_to_string(format!("{into}/{path}")).expect("read");
    assert_eq!(read("work"), "1\n");
    assert_eq!(read("anyrig-output/out"), "began at 0\n");
    assert!(read("anyrig-output/ended").starts_with("3 "));
    alone.is_over();
}

/// Deleting the saves by hand takes no result, and nothing of another job or of a person.
#[test]
fn deleting_the_saves_of_a_job_takes_nothing_else() {
    let alone = Alone::new();
    let bucket = alone.bucket("both");
    let cloud = alone.computer.cloud();
    let more = [
        "--save",
        "work",
        "--save-to",
        "both",
        "--results-to",
        "both",
    ];
    let id = alone.start(&[&more[..], &["--pull", "work", "--end"]].concat());
    alone.saves(&id, 1);
    let others = ["mine.txt", "anyrig/saves/other/a/0001"];
    for other in others {
        cloud.put_by_hand(&bucket, other, "theirs");
    }
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    let left = |place: &str| {
        let place = format!("anyrig/saves/{id}/{place}/");
        let files = alone.files(&bucket);
        files.iter().filter(|one| one.starts_with(&place)).count()
    };
    assert_ne!((left("a"), left("r")), (0, 0));
    alone.computer.result(&["jobs", "delete-saves", &id]);
    assert_eq!((left("a"), left("b")), (0, 0));
    assert_ne!(left("r"), 0);
    let files = alone.files(&bucket);
    assert!(
        others
            .iter()
            .all(|one| files.iter().any(|file| file == one))
    );
    alone
        .computer
        .result(&["jobs", "fetch", &id, "--results", "--into", "got"]);
    alone.is_over();
}

/// It ended by itself, and then its server was taken back before anybody looked. It may go on, and it does not, because
/// the bucket says that it ended.
#[test]
fn a_job_whose_bucket_says_that_it_ended_never_begins_again() {
    let alone = Alone::new();
    let bucket = alone.bucket("saves");
    let id = alone.start(&[&GOES_ON[..], &SAVES].concat());
    alone.saves(&id, 1);
    alone.lets_it_end();
    wait("its last word", || {
        let files = alone.files(&bucket);
        files
            .iter()
            .any(|one| one.ends_with("/ended"))
            .then_some(())
    });
    alone.takes_back();
    let (code, ended) = alone.waits(&id);
    assert_eq!(code, 3, "{ended}");
    assert_eq!(alone.computer.cloud().starts(), 1);
    assert_eq!(alone.began().len(), 1);
    alone.is_over();
}

/// What the job can still add counts before its server gets an address, or a cap would hold only on paper.
#[test]
fn what_a_job_may_save_counts_against_the_caps_until_it_is_over() {
    let alone = Alone::new();
    alone.bucket("saves");
    let size = || {
        let all = alone.computer.result(&["bucket", "ls"]);
        all["kept"][0]["per_month"].as_u64().expect("a price")
    };
    // Room for the server of four hours, and for little more.
    write_config(&alone.computer, &CONFIG.replace("day = 10", "day = 2"));
    let large = [&SAVES[..], &["--save-most", "2000G"]].concat();
    let script = alone.script();
    let words = Alone::words(&large, &script);
    let (code, answer) = alone.computer.json_of(&words);
    assert_eq!(code, i32::from(Cause::CapReached.exit_code()), "{answer}");
    assert_eq!(alone.computer.cloud().starts(), 0, "{answer}");

    let id = alone.start(&[&SAVES[..], &["--save-most", "10G"]].concat());
    let meanwhile = size();
    alone.computer.result(&["jobs", "stop", &id]);
    assert!(size() < meanwhile, "two saves of 10 GiB could have come");
}

/// Work that may hold a secret stays on the server, in every save.
#[test]
fn no_file_that_may_hold_a_secret_goes_into_a_save() {
    let alone = Alone::new();
    let bucket = alone.bucket("saves");
    let script = format!(
        "mkdir -p all/.ssh; echo HushToken >all/.env; echo HushToken >all/.ssh/id; echo x >all/fine; {}",
        alone.script()
    );
    let more = ["--save", "all", "--save-to", "saves"];
    let started = alone.computer.result_of(&Alone::words(&more, &script));
    let id = started["job"]["job"]["id"].as_str().expect("an ID");
    alone.begins();
    alone.saves(id, 1);
    let held = alone.computer.cloud().files_in(&bucket);
    let held: Vec<_> = held.values().flatten().copied().collect();
    let held = String::from_utf8_lossy(&held).into_owned();
    assert!(held.contains("all/fine") && !held.contains("HushToken"));
    let said = alone.computer.run(&["jobs", "show", id]);
    assert!(text(&said.stdout).contains("whole") || text(&said.stdout).contains("Save"));
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(1));
    alone.computer.result(&["jobs", "stop", id]);
}
