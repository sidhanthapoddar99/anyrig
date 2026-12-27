//! What the providers are asked without changing anything.

use std::path::Path;

use anyrig_base::{clock::Clock, random};
use anyrig_config::Config;
use anyrig_provider_contract::Provider;

use anyrig_fake::NAME;

use super::*;
use crate::Providers;
use crate::{
    accounts::{self, Checked, State as Ready},
    everything::{Held, Kind, Whose},
    jobs::Search,
    types,
};

/// Two accounts. The cloud of the second one is another one, which each test may silence.
const TWO: &str = "defaults.account = \"work\"\ncaps.day = 10\n\
    [accounts.work]\nprovider = \"fake\"\nprofile = \"p\"\nregion = \"nowhere-1\"\n\
    [accounts.other]\nprovider = \"fake\"\nprofile = \"other\"\nregion = \"nowhere-1\"\n";

fn cloud(profile: &str, home: &Path) -> Fake {
    if profile == "other" {
        Fake::at(&home.join("other"))
    } else {
        Fake::at(home)
    }
}

const BOTH: Providers = Providers {
    open: |_, profile, _, home| Ok(Box::new(cloud(profile, home.root()))),
    ..PROVIDERS
};

/// A home with two accounts, and the cloud of the second one.
fn two(rig: &Rig) -> (Config, Fake) {
    files::write_private(&rig.home.config(), TWO.as_bytes()).expect("written");
    std::fs::create_dir(rig.home.root().join("other")).expect("made");
    let config = Config::read(&rig.home.config(), &[NAME]).expect("a config");
    (config, cloud("other", rig.home.root()))
}

#[test]
fn an_account_says_whose_it_is_whether_it_may_start_and_what_is_missing() {
    let rig = Rig::new(DAY);
    let one = || rig.jobs.accounts().expect("an answer").remove(0);
    let ready = one();
    assert_eq!(ready.state, Ready::Ready, "{ready:?}");
    assert_eq!(ready.may_start, Some(true));
    assert_eq!(ready.asked_about.as_deref(), Some(TYPE));
    assert!(ready.account_id.is_some() && ready.missing.is_empty());

    for (on, trouble, state, may_start, cause) in [
        (
            Operation::Account,
            Trouble::NoLogin,
            Ready::NotReady,
            None,
            Cause::NoLogin,
        ),
        (
            Operation::Account,
            Trouble::LoginExpired,
            Ready::NotReady,
            None,
            Cause::LoginExpired,
        ),
        (
            Operation::Account,
            Trouble::Offline,
            Ready::CannotTell,
            None,
            Cause::Unreachable,
        ),
        (
            Operation::MayStart,
            Trouble::NotAllowed,
            Ready::NotReady,
            Some(false),
            Cause::NotAllowed,
        ),
        (
            Operation::MayStart,
            Trouble::LostAnswer,
            Ready::CannotTell,
            None,
            Cause::CannotTell,
        ),
    ] {
        rig.fake.make_trouble(on, trouble);
        let checked = one();
        let its = (checked.state, checked.may_start, checked.missing[0].cause);
        assert_eq!(its, (state, may_start, cause), "{trouble:?}: {checked:?}");
        assert_eq!(checked.account_id.is_some(), on == Operation::MayStart);
        assert!(!checked.missing[0].fix.is_empty());
        assert!(
            !checked.missing[0].fix.contains("running"),
            "nothing runs: {checked:?}"
        );
    }
    assert_eq!((rig.fake.starts(), rig.fake.held().len()), (0, 0));
}

#[test]
fn an_account_that_no_cap_covers_or_that_has_no_region_is_not_ready() {
    let rig = Rig::new("");
    let checked = rig.jobs.accounts().expect("an answer").remove(0);
    assert_eq!(
        (checked.state, checked.may_start),
        (Ready::NotReady, Some(true))
    );
    assert_eq!(checked.missing[0].cause, Cause::NoCap);
    let text = "caps.day = 1\n[accounts.work]\nprovider = \"fake\"\nprofile = \"p\"\n";
    files::write_private(&rig.home.config(), text.as_bytes()).expect("written");
    let checked = rig.jobs.accounts().expect("an answer").remove(0);
    assert_eq!(
        (checked.state, checked.may_start),
        (Ready::CannotTell, None)
    );
    assert!(checked.missing[0].fix.contains("region"), "{checked:?}");
}

#[test]
fn an_account_of_a_provider_that_is_not_built_is_asked_nothing() {
    let rig = Rig::new(DAY);
    let (config, _) = two(&rig);
    let none = Providers {
        is_built: |_| false,
        open: |_, _, _, _| panic!("nobody may open it"),
        ..PROVIDERS
    };
    let all = accounts::check(none, &rig.home, &config, accounts::LIMIT);
    let is_so = |one: &Checked| one.state == Ready::NotBuilt && one.missing.len() == 1;
    assert!(all.len() == 2 && all.iter().all(is_so), "{all:?}");
}

/// The second account never answers. The first one is there all the same, and soon.
#[test]
fn one_provider_that_says_nothing_holds_up_no_other() {
    let rig = Rig::new(DAY);
    let (config, silent) = two(&rig);
    let limit = Duration::from_millis(700);
    let began = Instant::now();
    silent.make_trouble(Operation::MayStart, Trouble::NeverAnswers);
    let all = accounts::check(BOTH, &rig.home, &config, limit);
    let states: Vec<_> = all
        .iter()
        .map(|one| (one.account.as_str(), one.state))
        .collect();
    assert_eq!(
        states,
        [("other", Ready::CannotTell), ("work", Ready::Ready)]
    );
    assert!(
        all[0].missing[0].message.contains("did not answer"),
        "{all:?}"
    );

    silent.make_trouble(Operation::Offers, Trouble::NeverAnswers);
    let any = types::Filter::default();
    let listing = types::list(BOTH, &rig.home, &config, &any, limit).expect("a list");
    assert!(listing.asked[0].problem.is_some() && listing.asked[1].problem.is_none());
    assert!(listing.types.iter().all(|one| one.account == "work"));
    assert_eq!(listing.types.len(), 1);

    silent.make_trouble(Operation::Everything, Trouble::NeverAnswers);
    rig.fake.start_by_hand("theirs");
    let all = crate::everything::list(BOTH, &rig.home, &config, None, limit).expect("a list");
    assert!(all[0].problem.is_some() && all[0].things.is_empty());
    assert_eq!(all[1].things.len(), 1);
    assert!(began.elapsed() < Duration::from_secs(10));
}

#[test]
fn types_are_found_by_need_and_the_cheapest_comes_first() {
    let rig = Rig::new(DAY);
    rig.fake.rent_more_types();
    rig.fake.pass_time(SignedDuration::from_hours(1));
    let find = |need: &str| {
        let search = Search {
            need: need.to_owned(),
            ..Search::default()
        };
        let listing = rig.jobs.types(&search).expect("a list");
        assert_eq!(listing.asked[0].types, 7);
        let names = listing.types.into_iter().map(|one| one.server_type);
        names.collect::<Vec<_>>()
    };
    assert_eq!(find("")[..2], ["z9.secret", "t3.small"], "all of them");
    assert_eq!(
        find("cpus=32,mem=64G"),
        ["c7g.8xlarge", "c7a.8xlarge", "g5.12xlarge"]
    );
    assert_eq!(
        find("cpus=32,mem=64G,arch=x86_64"),
        ["c7a.8xlarge", "g5.12xlarge"]
    );
    assert_eq!(find("gpu=1"), ["g5.xlarge", "g5.12xlarge"]);
    assert_eq!(find("gpu=2,usd=6"), Vec::<String>::new());
    // It is the cheapest, and nobody knows what it has.
    assert!(!find("cpus=1").contains(&"z9.secret".to_owned()));
    let all = rig.jobs.types(&Search::default()).expect("a list").types;
    assert_eq!(
        (all[0].has.cpus.as_str(), all[0].specs.cpus),
        ("not known", None)
    );

    let wrong = Search {
        need: "cpus".to_owned(),
        ..Search::default()
    };
    assert_eq!(
        rig.jobs.types(&wrong).expect_err("no need").cause,
        Cause::Usage
    );
}

#[test]
fn everything_on_the_account_is_named_by_whose_it_is_and_nothing_changes() {
    let rig = Rig::new(DAY);
    let ours = rig.started("demo");
    let provider_id = rig.fake.held()[0].id.clone();
    let theirs = rig.fake.start_by_hand("their\u{202e} database");
    let copy = rig.fake.copy_tag(&provider_id);
    let tag = random::record_id(rig.fake.now()).expect("an ID");
    let foreign = rig.fake.start_elsewhere("far", &tag);
    let records = || {
        let store = Store::open(&rig.home).expect("a store");
        store.list(false).expect("read").sound
    };
    let before = (rig.fake.held().len(), rig.fake.disks(), records());
    let all = rig.jobs.everything().expect("a list");
    let of = |id: &str| -> &Held {
        let mut things = all[0].things.iter();
        things.find(|one| one.id == id).expect(id)
    };
    assert_eq!(
        (of(&provider_id).whose, &of(&provider_id).server),
        (Whose::Ours, &Some(ours.clone()))
    );
    assert_eq!(
        (of(&copy).whose, &of(&copy).server),
        (Whose::CopiedTag, &Some(ours))
    );
    assert_eq!(
        (of(&theirs).whose, &of(&theirs).server),
        (Whose::SomebodyElse, &None)
    );
    assert_eq!(of(&theirs).name.as_deref(), Some("their? database"));
    assert_eq!(of(&provider_id).name.as_deref(), Some("demo"));
    assert_eq!(of(&foreign).whose, Whose::OtherAnyrig);
    assert!(all[0].things.iter().all(|one| one.kind == Kind::Server));
    assert_eq!(all[0].regions, ["nowhere-1"]);
    assert_eq!((rig.fake.held().len(), rig.fake.disks(), records()), before);
}

#[test]
fn a_region_that_fails_hides_nothing_in_another_one() {
    let rig = Rig::new(DAY);
    let ours = rig.started("demo");
    // The account goes to another region, and the server stays where it was started.
    let config = std::fs::read_to_string(rig.home.config()).expect("read");
    let moved = config.replace("nowhere-1", "nowhere-2");
    assert_ne!(config, moved);
    files::write_private(&rig.home.config(), moved.as_bytes()).expect("written");
    let all = rig.jobs.everything().expect("a list");
    assert_eq!(all[0].things.len(), 1);
    assert_eq!(all[0].things[0].server.as_ref(), Some(&ours));
    assert_eq!(all[0].regions, ["nowhere-1"]);
    assert_eq!(all[0].unseen, ["nowhere-2"]);
    let why = all[0].problem.as_ref().expect("there may be more");
    assert_eq!(why.cause, Cause::WrongRegion);
    assert_eq!(all[0].not_seen(), "nowhere-2 of work");
}

/// Such a provider gives all that it has for each region that it is asked about.
#[cfg(target_os = "linux")]
#[test]
fn a_thing_that_every_region_names_is_listed_once_where_it_was_started() {
    let rig = Rig::new(DAY);
    rig.fake.be_a_market(anyrig_fake::Market {
        has_no_regions: true,
        ..anyrig_fake::Market::default()
    });
    let ours = rig.started("demo");
    let theirs = rig.fake.start_by_hand("theirs");
    let config = std::fs::read_to_string(rig.home.config()).expect("read");
    // The one with the server's own region is asked too, and comes behind this one.
    let moved = config.replace("nowhere-1", "anywhere");
    files::write_private(&rig.home.config(), moved.as_bytes()).expect("written");
    let listed = || {
        let mut all = rig.jobs.everything().expect("a list");
        let one = all.remove(0);
        assert_eq!((one.regions.len(), one.things.len()), (2, 2), "{one:?}");
        let mut things = one.things.into_iter();
        let its = things.find(|its| its.server.as_ref() == Some(&ours));
        let its = its.expect("ours");
        assert_eq!(its.region, "nowhere-1");
        (one.old.is_some(), its.state)
    };
    assert_eq!(listed(), (false, "running".to_owned()));

    // One of the two answers is an old one now, and what the new one says counts.
    let of_ours = |one: &anyrig_fake::Held| one.id != theirs;
    let there = rig.fake.held().into_iter().find(of_ours).expect("ours");
    rig.fake.pause(&there.id, true);
    for file in std::fs::read_dir(rig.home.answer("any").with_file_name("")).expect("read") {
        let file = file.expect("a file").path();
        let bytes = std::fs::read(&file).expect("read");
        let mut kept: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
        for at in ["/at", "/good/0"] {
            if let Some(at) = kept.pointer_mut(at) {
                *at = (at.as_u64().expect("a time") - 60_000).into();
            }
        }
        std::fs::write(&file, kept.to_string()).expect("written");
    }
    rig.fake
        .make_trouble(Operation::Everything, Trouble::TooManyRequests);
    assert_eq!(listed(), (true, "stopped".to_owned()));
}

/// What a server leaves behind bills on, also where none is open any more.
#[test]
fn still_billing_looks_where_a_server_ever_was_and_says_where() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    rig.jobs.end("e", &[id], "demo").expect("it begins");
    assert_eq!(rig.result("e").state, State::Done);
    let snapshot = rig.fake.keep_snapshot(5_000_000_000);
    let config = std::fs::read_to_string(rig.home.config()).expect("read");
    let moved = config.replace("nowhere-1", "nowhere-2");
    files::write_private(&rig.home.config(), moved.as_bytes()).expect("written");
    let still = rig.jobs.still_billing().expect("an answer");
    assert_eq!(still.looked_in, ["nowhere-1 of work"]);
    let not_seen = still.not_seen.iter().map(|one| one.what.as_str());
    assert_eq!(not_seen.collect::<Vec<_>>(), ["nowhere-2 of work"]);
    assert!(still.problems.is_empty(), "its reason stands beside it");
    assert!(still.at_least);
    assert!(
        still
            .things
            .iter()
            .any(|one| one.id.as_ref() == Some(&snapshot))
    );
}

#[test]
fn a_disk_that_nobody_holds_is_listed_with_the_server_it_belonged_to() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    rig.fake.let_disks_stay();
    let held = rig.fake.held()[0].clone();
    rig.fake.end_in_console(&held.id);
    let all = rig.jobs.everything().expect("a list");
    let disk = &all[0].things[0];
    assert_eq!((disk.kind, &disk.id), (Kind::Disk, &held.disks[0]));
    assert_eq!((disk.whose, &disk.server), (Whose::Ours, &Some(id)));
    assert_eq!(rig.fake.name(), NAME);
}

/// The look at one login waits for an answer that does not come. An end that is due at another one is over by then.
#[test]
fn an_end_that_is_due_waits_for_no_other_login() {
    let team = "[accounts.team]\nprovider = \"fake\"\nprofile = \"q\"\nregion = \"nowhere-1\"\n";
    let rig = Rig::with(
        &format!("{DAY}\n{team}"),
        Providers {
            answer: Duration::from_secs(4),
            ..PROVIDERS
        },
    );
    let due = rig.started("due");
    let theirs = Form {
        account: "team".to_owned(),
        time: "8h".to_owned(),
        ..named("theirs")
    };
    let most = Usd::from_micros(4 * TWO_HOURS.micros());
    let start = rig.jobs.start("theirs", &theirs, most, None);
    start.expect("it begins");
    let theirs = rig.result("theirs").servers[0].clone();
    let id = |its: &RecordId| {
        let its = rig
            .record(its)
            .server()
            .and_then(|its| its.provider_id.clone());
        its.expect("an ID")
    };
    rig.fake.break_timer(&id(&due));
    rig.fake
        .pass_time(SignedDuration::from_hours(2) + SignedDuration::from_mins(20));
    rig.fake.keep_quiet_about(&id(&theirs), true);
    let start = rig.jobs.start("more", &named("more"), TWO_HOURS, None);
    start.expect("it begins");
    let state = || rig.record(&due).server().map(|its| its.state);
    let began = Instant::now();
    while state() != Some(anyrig_types::server::ServerState::Gone) {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "it was never ended"
        );
        assert!(rig.job("more").state.is_at_work(), "the look came first");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(rig.job("more").state.is_at_work(), "the look came first");
    assert_eq!(rig.result("more").state, State::Done);
}
