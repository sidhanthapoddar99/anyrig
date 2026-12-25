//! A job whose place was left to anyrig. Its next server is chosen anew inside of what the person agreed to: at the
//! prices, the caps and the quotas of that moment, never at a login that came later, and never two at once.

use anyrig_fake::{ELSEWHERE, Market, Operation, REGION, Trouble};
use jiff::SignedDuration;
use serde_json::{Value, json};

use super::Alone;
use crate::computer::{CONFIG, text, write_config};

const PAUSE: SignedDuration = SignedDuration::from_mins(10);
/// Two CPUs anywhere, for as long as the goal of a person takes, and paid by any account.
const ANYWHERE: [&str; 11] = [
    "jobs",
    "start",
    "--need",
    "cpus=2,mem=1G",
    "--account",
    "any",
    "--within",
    "12h",
    "--name",
    "demo",
    "--yes",
];
const MOST: [&str; 2] = ["--max-usd", "4"];
/// One more account at the same provider. Where two cost the same, the first by its name is chosen.
const EARLIER: &str =
    "\n[accounts.aaa]\nprovider = \"fake\"\nprofile = \"aaa\"\nregion = \"nowhere-1\"\n";

impl Alone {
    /// Starts a job wherever it is best, and sees it run there.
    fn starts_anywhere(&self, more: &[&str]) -> String {
        self.starts_for(&MOST, more)
    }

    fn starts_for(&self, most: &[&str], more: &[&str]) -> String {
        let script = self.script();
        let words = [
            &ANYWHERE[..],
            most,
            more,
            &["--json", "--", "sh", "-c", &script],
        ]
        .concat();
        let started = self.computer.result_of(&words);
        self.begins();
        let id = started["job"]["job"]["id"].as_str().expect("an ID");
        self.show(id);
        id.to_owned()
    }

    /// The only server of the job that runs.
    #[track_caller]
    fn server(&self) -> Value {
        let all = self.computer.result(&["ps"]);
        let mut all = all["servers"].as_array().expect("a list").clone();
        all.retain(|one| one["name"] == "demo");
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    fn state_later(&self, id: &str) -> Value {
        self.computer.a_while_later();
        self.show(id)
    }

    fn account_now(&self) -> String {
        let words = ["choose", "--need", "cpus=2,mem=1G", "--account", "any"];
        let chosen = self.computer.result(&words);
        let name = chosen["machine"]["account"].as_str();
        name.expect("an account").to_owned()
    }
}

/// The type that was the cheapest is gone from the market, so the next one that fits is taken, and the person can read
/// why.
#[test]
fn the_next_server_is_the_best_one_of_that_moment() {
    let alone = Alone::new();
    let cloud = alone.computer.cloud();
    cloud.rent_more_types();
    let id = alone.starts_anywhere(&["--for", "1h", "--end"]);
    assert_eq!(alone.server()["server_type"], "t3.small");
    alone.takes_back();
    cloud.be_a_market(Market {
        sells_once: true,
        ..Market::default()
    });
    alone.computer.up("other", &["--for", "1h"]);
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "running", "{shown}");
    let its = alone.server();
    assert_eq!(its["server_type"], "m7a.4xlarge", "{its}");
    let why = its["chosen_because"].as_str().expect("a reason");
    assert!(why.starts_with("m7a.4xlarge in work for $1.20"), "{why}");
    alone.begins_again(2);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    assert_eq!(cloud.starts(), 3);
}

/// The price of that moment meets what is left of the most for all servers.
#[test]
fn a_price_that_went_up_meanwhile_is_asked_anew_and_meets_the_most_of_the_job() {
    let alone = Alone::new();
    // Four hours cost 1.44, and twice as much is more than is left.
    let id = alone.starts_for(&["--max-usd", "2.5"], &[]);
    alone.takes_back();
    alone.computer.cloud().raise_price();
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "out-of-money", "{shown}");
    assert_eq!(alone.computer.cloud().starts(), 1);
    alone.is_over();
}

#[test]
fn a_cap_that_was_lowered_meanwhile_leaves_no_place_for_the_next_server() {
    let alone = Alone::new();
    let id = alone.starts_anywhere(&[]);
    write_config(&alone.computer, &CONFIG.replace("day = 10", "day = 1"));
    alone.takes_back();
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "out-of-money", "{shown}");
    let why = shown["job"]["why"].as_str().expect("text");
    assert!(why.contains("the cap of"), "{why}");
    assert_eq!(alone.computer.cloud().starts(), 1);
    alone.is_over();
}

/// The person agreed to the accounts of that day. A new one may belong to somebody else.
#[test]
fn an_account_that_came_later_pays_for_no_server_of_the_job() {
    let alone = Alone::new();
    let id = alone.starts_anywhere(&[]);
    assert_eq!(alone.server()["account"], "work");
    write_config(&alone.computer, &format!("{CONFIG}{EARLIER}"));
    assert_eq!(
        alone.account_now(),
        "aaa",
        "anybody else would get this one"
    );
    alone.takes_back();
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "running", "{shown}");
    assert_eq!(alone.server()["account"], "work");
    alone.computer.result(&["jobs", "stop", &id]);
}

/// Nobody may pay any more, which is no word of a provider that it has none.
#[test]
fn a_login_that_left_the_config_makes_the_job_wait_and_uses_up_no_try() {
    let alone = Alone::new();
    let id = alone.starts_anywhere(&[]);
    let other = CONFIG.replace("profile = \"default\"", "profile = \"other\"");
    write_config(&alone.computer, &other);
    alone.takes_back();
    for _ in 0..4 {
        let shown = alone.state_later(&id);
        assert_eq!(shown["job"]["state"], "waiting", "{shown}");
        assert_eq!(shown["job"]["again"]["failed"], 0, "{shown}");
        alone
            .computer
            .cloud()
            .pass_time(SignedDuration::from_mins(1));
    }
    assert_eq!(alone.computer.cloud().starts(), 1);
    write_config(&alone.computer, CONFIG);
    assert_eq!(alone.state_later(&id)["job"]["state"], "running");
    alone.computer.result(&["jobs", "stop", &id]);
}

/// A place that has none is left out of the next choice, so the job does not wait for the same no three times.
#[test]
fn after_a_place_that_had_none_the_next_try_is_elsewhere() {
    let alone = Alone::new();
    let cloud = alone.computer.cloud();
    cloud.go_wide();
    let id = alone.starts_anywhere(&["--region", "any"]);
    assert_eq!(alone.server()["region"], REGION);
    alone.takes_back();
    cloud.make_trouble(Operation::Start, Trouble::NoCapacity);
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "waiting", "{shown}");
    let not_there = &shown["job"]["again"]["not_there"];
    assert_eq!(not_there[0]["region"], REGION, "{shown}");
    cloud.pass_time(PAUSE);
    let shown = alone.state_later(&id);
    assert_eq!(shown["job"]["state"], "running", "{shown}");
    assert_eq!(alone.server()["region"], ELSEWHERE);
    alone.begins_again(2);
    // Once it runs there, nothing is held against the first place any more.
    let shown = alone.show(&id);
    assert_eq!(shown["job"]["again"]["not_there"], json!(null), "{shown}");
    alone.computer.result(&["jobs", "stop", &id]);
}

/// The person reads beforehand where the later servers may run, because they agree to all of them at once.
#[test]
fn the_plan_says_that_the_next_place_is_chosen_anew_and_at_which_accounts() {
    let alone = Alone::new();
    write_config(&alone.computer, &format!("{CONFIG}{EARLIER}"));
    let mut words: Vec<_> = ANYWHERE
        .iter()
        .copied()
        .filter(|one| *one != "--yes")
        .collect();
    words.extend(MOST);
    words.extend(["--dry-run", "--", "train"]);
    let said = alone.computer.run(&words);
    let said = text(&said.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        said.contains("chosen like this one, by the prices, caps and quotas of that moment, and only at accounts aaa, work"),
        "{said}"
    );
    // One place that the person named stays that place.
    let named = [
        &super::START[..6],
        &[
            "--within",
            "12h",
            "--max-usd",
            "4",
            "--dry-run",
            "--",
            "train",
        ],
    ]
    .concat();
    let said = alone.computer.run(&named);
    let said = text(&said.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        said.contains("Goes on with another server") && !said.contains("chosen like"),
        "{said}"
    );
}

/// Whoever goes on after a program was killed may choose another place by now. While a server may run for the job,
/// that one is asked for again and no second one.
#[test]
fn a_choice_that_would_be_another_one_by_now_never_makes_a_second_server() {
    for step in [
        "job.next-recorded",
        "start.recorded",
        "start.asked",
        "start.id-written",
        "start.answered",
        "start.marked",
        "job.next-started",
        "job.asked",
    ] {
        let alone = Alone::new();
        let cloud = alone.computer.cloud();
        cloud.go_wide();
        let id = alone.starts_anywhere(&["--region", "any", "--save", "work", "--end"]);
        cloud.pass_time(PAUSE);
        alone.state_later(&id);
        alone.takes_back();
        drop(alone.computer.until(step, &["jobs", "show", &id]));
        // Of two places that cost the same the account's own region goes first, and that is the other one now.
        write_config(&alone.computer, &CONFIG.replace(REGION, ELSEWHERE));
        alone.goes_on_once(&id, step);
    }
}

/// The server may run although nobody heard of it, so nothing is chosen anew before that is known.
#[test]
fn an_answer_that_is_lost_is_asked_for_again_at_the_same_place() {
    let alone = Alone::new();
    let cloud = alone.computer.cloud();
    cloud.go_wide();
    let id = alone.starts_anywhere(&["--region", "any", "--end"]);
    cloud.make_trouble(Operation::Start, Trouble::LostAnswer);
    alone.takes_back();
    alone.state_later(&id);
    write_config(&alone.computer, &CONFIG.replace(REGION, ELSEWHERE));
    for _ in 0..4 {
        cloud.pass_time(SignedDuration::from_mins(1));
        alone.state_later(&id);
        assert!(alone.servers().len() <= 1);
    }
    assert_eq!(alone.server()["region"], REGION);
    alone.begins_again(2);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    alone.is_over();
}
