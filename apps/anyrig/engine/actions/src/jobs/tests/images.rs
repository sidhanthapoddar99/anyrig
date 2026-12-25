//! A start from a disk that is kept. It lies in one account and one region and needs a disk that is large enough, so
//! the choice and every price know of it.

use anyrig_types::{kept::What, record::Body};

use super::*;
use crate::{
    choose::Chosen,
    jobs::{JobSearch, KeptAct},
};

/// So many GiB, of which the usual price pays for eight. The hundred others cost five cents an hour.
const LARGE: u32 = 108;
/// $0.36 an hour and those five cents.
const PER_HOUR: Usd = Usd::from_micros(410_000);

/// The login "far" opens an account of its own.
fn two() -> (Rig, Fake) {
    let (rig, far) = choosing::two();
    far.switch_account("210987654321");
    (rig, far)
}

impl Rig {
    /// The disk of a server that is gone again, by the ID of its snapshot.
    fn snapshot(&self) -> RecordId {
        let server = self.started("source");
        let act = KeptAct::MakeSnapshot {
            server: server.clone(),
            name: "disk".to_owned(),
            days: 7,
        };
        let quote = self.jobs.quote_kept(&act).expect("a quote");
        self.jobs
            .kept("keep", &act, &quote.seen, "")
            .expect("it begins");
        let kept = self.result("keep");
        assert_eq!(kept.state, State::Done, "{kept:?}");
        let all = Store::open(&self.home).expect("a store").list(true);
        let mut all = all.expect("the records").sound.into_iter();
        let id = all.find(|one| one.kept().is_some()).expect("it is kept").id;
        let there = self
            .record(&server)
            .server()
            .and_then(|its| its.provider_id.clone());
        self.fake.end_in_console(&there.expect("an ID"));
        id
    }

    /// The same as an image, as a build leaves one.
    fn image(&self) -> RecordId {
        let id = self.snapshot();
        let mut record = self.record(&id);
        if let Body::Kept(kept) = &mut record.body {
            kept.what = What::Image;
        }
        let store = Store::open(&self.home).expect("a store");
        store.write(|write| write.put(&record)).expect("written");
        id
    }

    /// What is set aside for this server.
    fn set_aside(&self, server: &RecordId) -> Usd {
        let open = Store::open(&self.home).and_then(|store| store.list(false));
        let mut open = open.expect("the records").sound.into_iter();
        let amount = open.find_map(|one| match one.body {
            Body::Reservation(its) if its.server == *server => Some(its.amount),
            _ => None,
        });
        amount.expect("money is set aside")
    }
}

fn from(image: &RecordId) -> Form {
    Form {
        account: "any".to_owned(),
        server_type: "cpus=2,mem=2G".to_owned(),
        time: "2h".to_owned(),
        image: Some(image.clone()),
        ..Form::default()
    }
}

/// Two hours of so many servers.
fn hours(servers: u64) -> Usd {
    Usd::from_micros(PER_HOUR.micros() * 2 * servers)
}

fn why_not(chosen: &Chosen, account: &str) -> String {
    let all = &chosen.left_out.accounts;
    let its = all.iter().find(|one| one.account == account);
    its.unwrap_or_else(|| panic!("{account} is not named: {all:?}"))
        .why
        .clone()
}

/// The other account is cheaper here, and it cannot start from this disk.
#[test]
fn a_choice_with_a_disk_stays_where_it_lies_and_says_why_the_others_are_out() {
    let (rig, far) = two();
    let disk = rig.snapshot();
    rig.fake.raise_price();
    let quote = rig.jobs.quote_start(&from(&disk)).expect("a quote");
    let chosen = quote.chosen.expect("anyrig chose");
    assert_eq!(chosen.machine.account.as_deref(), Some("work"));
    assert!(
        chosen
            .reason
            .contains("snapshot disk, which lies only in account work, nowhere-1"),
        "{}",
        chosen.reason
    );
    let why = why_not(&chosen, "far");
    assert_eq!(why, "image-elsewhere");
    let its = &chosen.left_out.accounts[0];
    assert!(
        its.says.contains("snapshot disk lies in account work"),
        "{its:?}"
    );
    let command = chosen.command.expect("a command");
    assert!(command.contains(&format!("--from {disk}")), "{command}");
    let said = quote.all.iter().find(|fact| fact.name == "Starts from");
    assert_eq!(said.expect("it is said").value, "snapshot disk");
    assert_eq!(quote.form.expect("the whole form").image, Some(disk));
    assert_eq!(far.starts(), 0);
}

#[test]
fn a_disk_starts_nothing_in_another_region_and_on_no_other_processor() {
    let (rig, _) = two();
    let disk = rig.snapshot();
    let region = Form {
        region: "elsewhere-1".to_owned(),
        ..from(&disk)
    };
    let arch = Form {
        server_type: "cpus=2,mem=2G,arch=arm".to_owned(),
        ..from(&disk)
    };
    for (form, cause) in [(region, Cause::WrongRegion), (arch, Cause::NoImage)] {
        let why = rig.jobs.quote_start(&form).expect_err("refused").refusal;
        assert_eq!(why.cause, cause, "{why:?}");
        assert!(why.message.contains("snapshot disk"), "{why:?}");
    }
}

/// One number: what is compared, what a person agrees to, and what is set aside. With several servers, with traffic
/// and with a least price, whether the place is chosen or named.
#[test]
fn the_larger_disk_is_in_the_number_that_is_compared_agreed_to_and_set_aside() {
    let (rig, _) = two();
    rig.fake.keeps_disks_of(LARGE);
    let disk = rig.snapshot();
    let named = Form {
        account: String::new(),
        server_type: TYPE.to_owned(),
        ..from(&disk)
    };
    let two_of_them = Form {
        count: "2".to_owned(),
        at_least: "1".to_owned(),
        ..from(&disk)
    };
    let cases = [
        ("one", from(&disk), 1),
        ("named", named, 1),
        ("two", two_of_them, 2),
    ];
    for (key, form, servers) in cases {
        let quote = rig.jobs.quote_start(&form).expect("a quote");
        assert_eq!(quote.most, hours(servers), "{key}");
        if let Some(chosen) = &quote.chosen {
            assert_eq!(chosen.most, Some(quote.most), "{key}");
        }
        let form = quote.form.unwrap_or(form);
        let begun = rig.jobs.start(key, &form, quote.most, None);
        begun.expect("it begins");
        let done = rig.result(key);
        assert_eq!(done.state, State::Done, "{done:?}");
        let set_aside = done.servers.iter().map(|id| rig.set_aside(id).micros());
        assert_eq!(Usd::from_micros(set_aside.sum()), quote.most, "{key}");
    }
    let disks = rig.fake.disks_of_servers();
    assert_eq!(
        disks.iter().filter(|gib| **gib == LARGE).count(),
        4,
        "{disks:?}"
    );
}

#[test]
fn traffic_and_a_least_price_count_beside_the_larger_disk() {
    let (rig, _) = two();
    let usd = |cents: u64| Usd::from_micros(cents * 10_000);
    rig.fake.keeps_disks_of(LARGE);
    let disk = rig.snapshot();
    rig.fake.costs_beside(usd(10), usd(1));
    let form = Form {
        traffic_out: "100G".to_owned(),
        ..from(&disk)
    };
    let quote = rig.jobs.quote_start(&form).expect("a quote");
    // Two hours at $0.41, and 100 GiB at a cent.
    assert_eq!(quote.most, usd(182));
    let form = quote.form.expect("the whole form");
    rig.jobs
        .start("k", &form, quote.most, None)
        .expect("it begins");
    let done = rig.result("k");
    assert_eq!(done.state, State::Done, "{done:?}");
    assert_eq!(rig.set_aside(&done.servers[0]), quote.most);
}

/// Nobody sells a disk of that size, so nothing starts, and it is said for the disk and not for the job.
#[test]
fn a_disk_that_no_server_gets_is_the_reason_that_a_person_reads() {
    let (rig, _) = two();
    rig.fake.keeps_disks_of(5000);
    let disk = rig.snapshot();
    let starts = rig.fake.starts();
    let why = rig.jobs.quote_start(&from(&disk)).expect_err("refused");
    let why = why.refusal;
    assert!(
        format!("{} {}", why.message, why.fix).contains("5000 GiB"),
        "{why:?}"
    );
    assert_eq!(rig.fake.starts(), starts);
}

/// Nobody typed the image, so the quote brings it into the form, and a form that lacks it is not the one that was
/// agreed to. The page that only looks counts it too.
#[test]
fn the_image_of_the_project_comes_into_the_form_and_no_form_starts_without_it() {
    let (rig, _) = two();
    rig.fake.keeps_disks_of(LARGE);
    let image = rig.image();
    rig.project("name = \"loom\"\nproviders = [\"fake\"]\nimage = \"disk\"\n");
    // One that names its place, and one that leaves it open.
    for (key, form) in [("named", named("demo")), ("open", from(&image))] {
        let form = Form {
            image: None,
            ..form
        };
        let quote = rig.jobs.quote_start(&form).expect("a quote");
        assert_eq!(quote.most, hours(1), "{key}");
        let filled = quote.form.expect("the whole form");
        assert_eq!(filled.image.as_ref(), Some(&image), "{key}");
        let without = Form {
            image: None,
            ..filled.clone()
        };
        let starts = rig.fake.starts();
        let why = rig
            .jobs
            .start("without", &without, quote.most, quote.project.clone());
        assert!(
            why.expect_err("refused")
                .refusal
                .message
                .contains("no image")
        );
        assert_eq!(rig.fake.starts(), starts);
        let begun = rig.jobs.start(key, &filled, quote.most, quote.project);
        begun.expect("it begins");
        let done = rig.result(key);
        assert_eq!(done.state, State::Done, "{done:?}");
        assert_eq!(rig.set_aside(&done.servers[0]), hours(1), "{key}");
        let its = rig.record(&done.servers[0]);
        assert_eq!(its.server().and_then(|its| its.from.as_ref()), Some(&image));
        let id = its.server().and_then(|its| its.provider_id.clone());
        rig.fake.end_in_console(&id.expect("an ID"));
    }
    let search = JobSearch {
        need: "cpus=2,mem=2G".to_owned(),
        time: "2h".to_owned(),
        ..JobSearch::default()
    };
    let chosen = rig.jobs.choose(&search).expect("a choice");
    assert_eq!(chosen.most, Some(hours(1)));
}

/// The page that only looks has no field for a disk. In a folder without a project it counts none.
#[test]
fn the_page_that_only_looks_counts_no_disk_that_nobody_named() {
    let (rig, _) = two();
    rig.fake.keeps_disks_of(LARGE);
    rig.snapshot();
    let search = JobSearch {
        need: "cpus=2,mem=2G".to_owned(),
        account: "any".to_owned(),
        time: "2h".to_owned(),
        ..JobSearch::default()
    };
    let chosen = rig.jobs.choose(&search).expect("a choice");
    assert!(chosen.most.expect("a price") < hours(1), "{chosen:?}");
}
