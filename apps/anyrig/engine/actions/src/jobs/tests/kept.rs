//! What a screen can do about buckets, snapshots and images, and the rules about their money.

use std::path::Path;

use anyrig_access::Ends;
use anyrig_base::stop::Asked;
use anyrig_config::Config;
use anyrig_fake::NAME;
use anyrig_types::{
    cause::Refusal,
    kept::{KeptState, UseFor, What},
    record::Body,
};

use super::*;
use crate::{
    Engine, container,
    jobs::{KeptAct, KeptSeen},
    kept::{copy::copy, given::place},
    run,
};

fn bucket(name: &str) -> KeptAct {
    KeptAct::MakeBucket {
        name: name.to_owned(),
        account: None,
        region: None,
        use_for: UseFor::Files,
        days: 30,
        most_gib: 10,
    }
}

impl Rig {
    fn seen(&self, act: &KeptAct) -> KeptSeen {
        self.jobs.quote_kept(act).expect("a quote").seen
    }

    fn does(&self, key: &str, act: &KeptAct, typed: &str) -> Job {
        let seen = self.seen(act);
        let begun = self.jobs.kept(key, act, &seen, typed);
        begun.expect("it begins");
        self.result(key)
    }

    fn engine(&self) -> Engine {
        let config = Config::read(&self.home.config(), &[NAME]).expect("a config");
        Engine::open(PROVIDERS, self.home.clone(), config).expect("an engine")
    }

    /// Everything that is kept, with its state.
    fn kept(&self) -> Vec<(RecordId, KeptState)> {
        let all = Store::open(&self.home).expect("a store").list(false);
        let all = all.expect("the records").sound.into_iter();
        all.filter_map(|record| Some((record.id.clone(), record.kept()?.state)))
            .collect()
    }
}

#[test]
fn a_bucket_that_no_cap_has_room_for_never_reaches_the_provider() {
    // 10 GiB cost $0.50 in a month.
    let rig = Rig::new("caps.month = 0.1");
    let act = bucket("results");
    let refusal = rig.jobs.quote_kept(&act).expect_err("refused");
    assert_eq!(refusal.cause, Cause::CapReached);
    let seen = KeptSeen {
        per_month: Usd::from_micros(500_000),
        files: 0,
        date: Some(anyrig_base::clock::Clock::now(&rig.fake) + SignedDuration::from_hours(24)),
    };
    rig.jobs.kept("k", &act, &seen, "").expect("it begins");
    assert_eq!(rig.result("k").state, State::Failed);
    assert_eq!(rig.fake.kept_left(), Vec::<String>::new());
}

#[test]
fn a_bucket_whose_answer_was_lost_is_found_again_and_not_made_twice() {
    let rig = Rig::new(DAY);
    rig.fake.make_trouble(Operation::Keep, Trouble::LostAnswer);
    rig.does("first", &bucket("results"), "");
    // The next act settles what is open first.
    rig.does("second", &bucket("others"), "");
    let ready = rig
        .kept()
        .into_iter()
        .filter(|(_, state)| *state == KeptState::Ready);
    assert_eq!(rig.fake.kept_left().len(), ready.count());
}

#[test]
fn a_deletion_needs_the_name_and_counts_until_the_provider_says_gone() {
    let rig = Rig::new(DAY);
    assert_eq!(rig.does("make", &bucket("results"), "").state, State::Done);
    let (id, _) = rig.kept()[0].clone();
    let act = KeptAct::Delete {
        what: What::Bucket,
        id: id.clone(),
    };
    let seen = rig.seen(&act);
    assert!(rig.jobs.kept("wrong", &act, &seen, "result").is_err());
    assert_eq!(rig.fake.kept_left().len(), 1);

    let copy = rig.fake.copy_kept_tag(&rig.fake.kept_left()[0]);
    assert_eq!(rig.does("right", &act, "results").state, State::Done);
    assert_eq!(rig.kept(), [(id, KeptState::Gone)]);
    assert_eq!(rig.fake.kept_left(), Vec::<String>::new());
    // Somebody else's thing with the same tag is still there.
    let provider = (PROVIDERS.open)(NAME, "p", None, &rig.home).expect("the fake");
    let there = run(async {
        provider
            .everything("nowhere-1")
            .await
            .map_err(Refusal::from)
    });
    let there = there.expect("a list");
    assert!(there.iter().any(|one| one.id == copy));
}

/// Whether a file below this folder holds these words.
fn holds(folder: &Path, words: &str) -> bool {
    std::fs::read_dir(folder)
        .expect("a folder")
        .flatten()
        .any(|one| {
            let (path, kind) = (one.path(), one.file_type().expect("a kind"));
            if kind.is_dir() {
                return holds(&path, words);
            }
            let text = kind.is_file().then(|| std::fs::read(&path).ok()).flatten();
            text.is_some_and(|text| String::from_utf8_lossy(&text).contains(words))
        })
}

#[test]
fn the_password_of_a_registry_stays_nowhere() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    let engine = rig.engine();
    let record = rig.record(&id);
    let host = engine.host(&record);
    let account = record.account.account_id.clone();
    let image = format!("{account}.registry.invalid/trainer:v2");
    let command = ["sh", "-c", "exit 7"].map(Into::into);
    let ran = run(async {
        let container = container::fetch(&engine, &record, &host, &image).await?;
        let wanted = anyrig_access::Wanted {
            command: &command,
            folder: None,
            samples: false,
            limit: None,
            container: None,
        };
        host.run_in(&container, &wanted, Ends::default(), &Asked::default())
            .await
    });
    let ran = ran.expect("it ran");
    assert_eq!(ran.exit_code, 7);
    let Body::Run(its) = &ran.record.body else {
        panic!("a run");
    };
    assert!(its.command[2].contains("@sha256:"), "{:?}", its.command);

    let there = record
        .server()
        .and_then(|server| server.provider_id.clone());
    let folder = rig
        .fake
        .server_folder(&there.expect("an ID"))
        .expect("a folder");
    assert!(!holds(&folder, anyrig_fake::REGISTRY_PASSWORD));
    assert!(!holds(rig.home.root(), anyrig_fake::REGISTRY_PASSWORD));
}

/// Over signed addresses, there and back, without the file that holds secrets.
#[test]
fn a_copy_takes_no_secrets_and_comes_back_whole() {
    let rig = Rig::new(DAY);
    let _links = rig.fake.answer_links();
    assert_eq!(rig.does("make", &bucket("results"), "").state, State::Done);
    let from = rig.home.root().with_file_name("from");
    std::fs::create_dir_all(from.join("deep")).expect("made");
    for (name, text) in [("a.txt", "one"), ("deep/b.txt", "two"), (".env", "TOKEN=x")] {
        std::fs::write(from.join(name), text).expect("written");
    }
    let to = rig.home.root().with_file_name("to");
    let words = |path: &Path| path.to_str().expect("a plain path").to_owned();
    let bucket = place("bucket:results/run").expect("a place");
    let engine = rig.engine();
    let asked = Asked::default();
    let sent = run(copy(
        &engine,
        &place(&words(&from)).expect("a place"),
        &bucket,
        false,
        &asked,
        &|_, _| {},
    ));
    let sent = sent.expect("it went there");
    assert_eq!((sent.files, sent.left_out.len()), (2, 1));
    let back = place(&words(&to)).expect("a place");
    run(copy(&engine, &bucket, &back, false, &asked, &|_, _| {})).expect("it came back");
    let text = |name: &str| std::fs::read_to_string(to.join(name)).ok();
    assert_eq!(text("a.txt").as_deref(), Some("one"));
    assert_eq!(text("deep/b.txt").as_deref(), Some("two"));
    assert_eq!(text(".env"), None);
    assert_eq!(rig.fake.open_pieces(), 0);
}
