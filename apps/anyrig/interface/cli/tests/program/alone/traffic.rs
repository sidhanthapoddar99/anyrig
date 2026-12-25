//! What the saves of a job cost on their way to a bucket. All that they can still cost counts from the first moment,
//! once, and goes down to what was sent. Nobody can stop them from far away, so a cap that has no room refuses before
//! a server costs anything.

use anyrig_fake::ELSEWHERE;
use anyrig_types::{cause::Cause, money::Usd};
use jiff::SignedDuration;
use serde_json::{Value, json};

use super::{Alone, START};
use crate::computer::{CONFIG, text, write_config};

/// What a GiB to the internet costs here: a dollar.
const EACH: Usd = Usd::from_micros(1_000_000);
const DOLLAR: u64 = 1_000_000;
/// Two hours of the one type.
const HOURS: u64 = 720_000;
/// Two hours with a save each half of one, so there can be four of them, one more when the provider takes the server
/// back, and one shortly before its end.
const SAVES: [&str; 10] = [
    "--for",
    "2h",
    "--save",
    "work",
    "--save-to",
    "saves",
    "--save-every",
    "30m",
    "--save-most",
    "1G",
];

impl Alone {
    /// A bucket for saves at home, and a provider that says what its traffic costs.
    fn with_a_price() -> Self {
        let alone = Self::new();
        let cloud = alone.computer.cloud();
        cloud.go_wide();
        cloud.costs_beside(Usd::ZERO, EACH);
        alone.bucket("saves");
        alone
    }

    /// The cap of a day, in dollars.
    fn may_spend(&self, day: &str) {
        let text = CONFIG.replace("day = 10", &format!("day = {day}"));
        write_config(&self.computer, &text);
    }

    fn far(&self) -> String {
        self.start(&[&SAVES[..], &["--region", ELSEWHERE, "--end"]].concat())
    }

    /// The most that the only server can cost.
    #[track_caller]
    fn most(&self) -> u64 {
        let all = self.computer.result(&["ps"]);
        let its = &all["servers"][0]["most_it_can_cost"];
        its.as_u64().unwrap_or_else(|| panic!("no amount: {all}"))
    }

    /// What the first server of the job cost, which is gone.
    #[track_caller]
    fn cost_of_the_first(&self) -> u64 {
        let all = self.computer.result(&["history"]);
        let all = all["servers"].as_array().expect("a list").clone();
        let gone = all.iter().find(|one| one["open"] == false);
        let gone = gone.unwrap_or_else(|| panic!("one is gone: {all:?}"));
        gone["cost_so_far"].as_u64().expect("an amount")
    }

    fn says(&self, more: &[&str]) -> String {
        let words = [&START[..6], more, &["--dry-run", "--", "train"]].concat();
        let said = self.computer.run(&words);
        let said = text(&said.stdout).split_whitespace();
        said.collect::<Vec<_>>().join(" ")
    }
}

#[test]
fn all_that_its_saves_can_send_counts_from_the_start_and_goes_down_to_what_was_sent() {
    let alone = Alone::with_a_price();
    let id = alone.far();
    assert_eq!(alone.most(), HOURS + 6 * DOLLAR);
    // The first save holds a few bytes. What is left of the time has room for four more of them.
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(20));
    alone.saves(&id, 1);
    let later = alone.most();
    assert!(
        (HOURS + 5 * DOLLAR..HOURS + 5 * DOLLAR + 100).contains(&later),
        "{later}"
    );
    // Another look counts the same save no second time.
    alone.computer.a_while_later();
    alone.show(&id);
    assert_eq!(alone.most(), later);
    alone.ends_with(0);
    assert_eq!(alone.waits(&id).0, 0);
    let cost = alone.cost_of_the_first();
    assert!(
        (1..DOLLAR).contains(&cost),
        "the hour and a few bytes: {cost}"
    );
    alone.is_over();
}

/// Between a server and a bucket in one region nothing is charged.
#[test]
fn in_the_region_of_its_bucket_nothing_counts_for_its_saves() {
    let alone = Alone::with_a_price();
    alone.start(&SAVES);
    assert_eq!(alone.most(), HOURS);
    let said = alone.says(&SAVES);
    assert!(!said.contains("Traffic of its saves"), "{said}");
}

#[test]
fn saves_that_the_caps_have_no_room_for_start_no_server_and_the_person_reads_what_helps() {
    let alone = Alone::with_a_price();
    let most = SAVES.map(|one| if one == "1G" { "3G" } else { one });
    let far = ["--region", ELSEWHERE];
    for place in [
        &START[2..4],
        &["--need", "cpus=2,mem=1G", "--account", "any"],
    ] {
        let words = [
            &["jobs", "start"],
            place,
            &most,
            &far,
            &["--yes", "--json", "--", "train"],
        ];
        let (code, answer) = alone.computer.json_of(&words.concat());
        assert_eq!(code, i32::from(Cause::CapReached.exit_code()), "{answer}");
        let fix = answer["error"]["fix"].as_str().expect("text");
        assert!(fix.contains("--save-most"), "{fix}");
    }
    assert_eq!(alone.computer.cloud().starts(), 0);
}

/// The person reads the amount before they agree, and that nobody knows it where nobody does.
#[test]
fn a_plan_says_what_the_saves_can_send_and_when_nobody_knows_its_price() {
    let far = [&SAVES[..], &["--region", ELSEWHERE]].concat();
    let alone = Alone::with_a_price();
    let said = alone.says(&far);
    assert!(
        said.contains("Most it can cost $6.72")
            && said.contains("up to $6.00 on the way to their bucket"),
        "{said}"
    );
    let alone = Alone::new();
    alone.computer.cloud().go_wide();
    alone.bucket("saves");
    let said = alone.says(&far);
    assert!(
        said.contains("Most it can cost $0.72")
            && said.contains("nobody says what it costs on the way to their bucket"),
        "{said}"
    );
}

/// Nobody hears any more what a server sent that was taken back, so what it can have sent since the last look stays
/// counted, and the next server has its own.
#[test]
fn a_server_that_was_taken_back_keeps_what_it_can_have_sent_since_somebody_looked() {
    let alone = Alone::with_a_price();
    let goes_on = ["--within", "12h", "--max-usd", "30"];
    let far = ["--region", ELSEWHERE, "--end"];
    alone.may_spend("40");
    let id = alone.start(&[&SAVES[..], &goes_on, &far].concat());
    alone.show(&id);
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(10));
    alone.takes_back();
    alone.computer.a_while_later();
    alone.show(&id);
    alone.begins_again(2);
    let cost = alone.cost_of_the_first();
    // Its hour, and the two saves that nobody can foresee: at a warning, and shortly before its end.
    assert_eq!(cost, HOURS / 2 + 2 * DOLLAR);
    // The next one can send as much as the first, and that counts beside what is gone.
    assert_eq!(alone.most(), HOURS + 6 * DOLLAR);
    alone.computer.result(&["jobs", "stop", &id]);
}

/// What the saves sent is in the cost of the servers of the job, in the report and in what is left of the caps, and
/// in each of them once.
#[test]
fn every_report_has_what_the_saves_sent_once() {
    let alone = Alone::with_a_price();
    alone.may_spend("40");
    let id = alone.lost_with_a_save();
    alone.computer.a_while_later();
    alone.show(&id);
    alone.begins_again(2);
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(20));
    alone.saves(&id, 2);
    alone.ends_with(0);
    assert_eq!(alone.waits(&id).0, 0);
    alone.computer.a_while_later();
    let past = alone.computer.result(&["history"]);
    let past = past["servers"].as_array().expect("a list").clone();
    let amount = |one: &Value, name: &str| one[name].as_u64().expect("an amount");
    let servers: u64 = past.iter().map(|one| amount(one, "cost_so_far")).sum();
    assert_eq!(past.len(), 2);
    // An hour of each, two saves of half a MiB, and the two that the first server can have sent unseen.
    let hours = HOURS;
    assert!(servers > hours + 2 * DOLLAR + 2 * HALF, "{servers}");
    assert_eq!(amount(&alone.show(&id), "cost_so_far"), servers);
    let bucket = alone.cost_of_the_bucket();
    let report = alone.computer.result(&["report"]);
    let total = amount(&report["total"], "cost");
    assert_eq!(total, servers + bucket, "{report}");
    let up = ["up", "--type", "t3.small", "--for", "1h", "--dry-run"];
    let left = alone.computer.result(&up)["caps"][0]["left"].clone();
    let ahead = alone.computer.result(&["bucket", "ls"])["kept"][0].clone();
    assert_eq!(
        left.as_u64().expect("an amount"),
        40 * DOLLAR - 360_000 - total,
        "{ahead}"
    );
}

/// A later end lets a job save more. Nobody can stop those saves from far away, so the extension asks the caps for them,
/// says what they can cost, and the next look at the job counts them no second time.
#[test]
fn a_later_end_asks_the_caps_for_the_saves_of_that_time() {
    let alone = Alone::with_a_price();
    let id = alone.far();
    alone.begins();
    alone.show(&id);
    let before = alone.most();
    assert_eq!(before, HOURS + 6 * DOLLAR);
    let all = alone.computer.result(&["ps"]);
    let server = all["servers"][0]["id"].as_str().expect("an ID").to_owned();
    let longer = |more: &[&str]| {
        let words = [&["extend", server.as_str(), "--for", "1h"], more].concat();
        alone.computer.json_of(&words)
    };
    // Two saves of that hour, one that nobody can place, and the hour are more than the cap has left.
    let (code, answer) = longer(&["--dry-run"]);
    assert_eq!(code, i32::from(Cause::CapReached.exit_code()), "{answer}");
    let (code, answer) = longer(&[]);
    assert_eq!(code, i32::from(Cause::CapReached.exit_code()), "{answer}");
    alone.show(&id);
    assert_eq!(alone.most(), before);
    alone.may_spend("40");
    let (code, answer) = longer(&[]);
    assert_eq!(code, 0, "{answer}");
    let its = &answer["result"];
    assert_eq!(its["adds"], json!(HOURS / 2 + 3 * DOLLAR), "{its}");
    assert_eq!(its["adds_for_saves"], json!(3 * DOLLAR), "{its}");
    assert_eq!(
        its["most_it_can_cost"],
        json!(before + HOURS / 2 + 3 * DOLLAR)
    );
    assert_eq!(alone.most(), before + HOURS / 2 + 3 * DOLLAR);
    // The look knows how many can follow in truth, which is never more.
    alone.show(&id);
    let after = alone.most();
    assert!(after <= before + HOURS / 2 + 3 * DOLLAR, "{after}");
    assert!(after >= before + HOURS / 2 + DOLLAR, "{after}");
    alone.computer.result(&["jobs", "stop", &id]);
}

/// Money was set aside for saves that no job ever sent, because the program died before there was a job.
#[test]
fn a_start_that_is_killed_before_there_is_a_job_leaves_nothing_counted_for_its_saves() {
    for step in ["start.recorded", "start.answered", "start.marked"] {
        let alone = Alone::with_a_price();
        let script = alone.script();
        let more = [&SAVES[..], &["--region", ELSEWHERE]].concat();
        drop(alone.computer.until(step, &Alone::words(&more, &script)));
        assert_eq!(alone.most(), HOURS + 6 * DOLLAR, "{step}");
        alone.somebody_starts_another();
        // One that the provider may still make counts until its own end.
        alone
            .computer
            .cloud()
            .pass_time(SignedDuration::from_hours(3));
        alone.somebody_starts_another();
        let up = ["up", "--type", "t3.small", "--for", "1h", "--dry-run"];
        let left = alone.computer.result(&up)["caps"][0]["left"].clone();
        let left = left.as_u64().expect("an amount");
        // At the most an hour of it, one of each other server, one that is planned, and the bucket.
        assert!(left > 8 * DOLLAR, "{step}: {left}");
        assert_eq!(
            alone.computer.result(&["ps"])["servers"],
            json!([]),
            "{step}"
        );
    }
}

/// The results are one more file on its way out, and once they are there nothing more can come.
#[test]
fn results_count_until_they_are_there() {
    let alone = Alone::with_a_price();
    let more = [
        "--for",
        "2h",
        "--results-to",
        "saves",
        "--region",
        ELSEWHERE,
    ];
    let words = |more: &[&str]| {
        let script = alone.script();
        let words = [&START[..], more, &["--json", "--", "sh", "-c", &script]].concat();
        alone.computer.json_of(&words)
    };
    // 20 GiB for 20 dollars are more than the cap.
    let (code, answer) = words(&more);
    assert_eq!(code, i32::from(Cause::CapReached.exit_code()), "{answer}");
    alone.may_spend("40");
    let (code, started) = words(&more);
    assert_eq!(code, 0, "{started}");
    assert_eq!(alone.most(), HOURS + 20 * DOLLAR);
    alone.begins();
    alone.ends_with(0);
    let id = started["result"]["job"]["job"]["id"]
        .as_str()
        .expect("an ID");
    let (_, ended) = alone.waits(id);
    assert_eq!(ended["ok"], json!(true), "{ended}");
    assert!(alone.most() < HOURS + 1000, "{}", alone.most());
}

impl Alone {
    fn cost_of_the_bucket(&self) -> u64 {
        let all = self.computer.result(&["bucket", "ls"]);
        all["kept"][0]["cost_so_far"].as_u64().expect("an amount")
    }

    /// A job that saved half a MiB to a bucket in another region and whose server was taken back.
    fn lost_with_a_save(&self) -> String {
        let script = format!("head -c 524288 /dev/urandom >big; {}", self.script());
        let goes_on = ["--within", "12h", "--max-usd", "30"];
        let far = ["--region", ELSEWHERE, "--end"];
        let more = [&SAVES[..], &["--save", "big"], &goes_on, &far].concat();
        let started = self.computer.result_of(&Self::words(&more, &script));
        self.begins();
        let id = started["job"]["job"]["id"]
            .as_str()
            .expect("an ID")
            .to_owned();
        self.computer
            .cloud()
            .pass_time(SignedDuration::from_mins(20));
        self.saves(&id, 1);
        self.computer.a_while_later();
        self.show(&id);
        self.takes_back();
        id
    }
}

/// What half a MiB costs that leaves a bucket at a dollar for a GiB.
const HALF: u64 = 488;

/// The next server reads the save, which leaves the bucket. It does that once, however often a program is killed that
/// brings it there.
#[test]
fn what_the_next_server_reads_back_counts_once_and_at_the_bucket() {
    for step in ["job.next-recorded", "job.next-started", "job.asked", "none"] {
        let alone = Alone::with_a_price();
        alone.may_spend("40");
        let id = alone.lost_with_a_save();
        let before = alone.cost_of_the_bucket();
        if step != "none" {
            drop(alone.computer.until(step, &["jobs", "show", &id]));
        }
        alone.computer.a_while_later();
        alone.show(&id);
        alone.begins_again(2);
        let more = alone.cost_of_the_bucket() - before;
        // A tar holds a little more than its files.
        assert!((HALF..HALF + 100).contains(&more), "{step}: {more}");
        alone.computer.result(&["jobs", "stop", &id]);
    }
}

/// Without room for that nobody pays for a server that could not get its save.
#[test]
fn a_cap_without_room_for_the_way_back_stops_the_job_before_its_next_server() {
    let alone = Alone::with_a_price();
    alone.may_spend("40");
    let id = alone.lost_with_a_save();
    // Half a MiB costs about fifty dollars now.
    let cloud = alone.computer.cloud();
    cloud.costs_beside(Usd::ZERO, Usd::from_micros(100_000 * DOLLAR));
    let shown = alone.show(&id);
    assert_eq!(shown["job"]["state"], "out-of-money", "{shown}");
    let why = shown["job"]["why"].as_str().expect("text");
    assert!(
        why.contains("read the last save out of its bucket"),
        "{why}"
    );
    assert_eq!(cloud.starts(), 1);
    alone.is_over();
}
