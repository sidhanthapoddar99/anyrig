//! A job that goes on with another server, because a person allowed that: from its newest whole save, under the most
//! for all of them, and with one server at a time.

use anyrig_fake::{Operation, Trouble};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::json;

use super::{Alone, GOES_ON};
use crate::computer::{CONFIG, PROJECT, write_config};

const PAUSE: SignedDuration = SignedDuration::from_mins(10);

impl Alone {
    /// One look at the job, a while after the last one.
    fn looks(&self, id: &str) -> serde_json::Value {
        self.computer.a_while_later();
        self.show(id)
    }

    fn state(&self, id: &str) -> String {
        let shown = self.looks(id);
        shown["job"]["state"].as_str().expect("a state").to_owned()
    }
}

#[test]
fn it_goes_on_with_another_server_from_the_beginning_when_nothing_is_saved() {
    let alone = Alone::new();
    let id = alone.start(&[&GOES_ON[..], &["--end"]].concat());
    alone.show(&id);
    alone.takes_back();
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "running", "{shown}");
    assert_eq!(shown["lost"][0]["ended_how"], "taken-back");
    alone.begins_again(2);
    assert_eq!(alone.computer.cloud().starts(), 2);
    assert_eq!(alone.servers().len(), 1);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    assert_eq!(
        alone.output(&id),
        "began at 0\nbegan at 0\n",
        "of both servers"
    );
    alone.is_over();
}

/// The work comes back, and the command is told which save it goes on from.
#[test]
fn it_goes_on_from_its_last_save_in_a_bucket() {
    let alone = Alone::new();
    alone.bucket("saves");
    let more = ["--save", "work", "--save-to", "saves", "--end"];
    let id = alone.start(&[&GOES_ON[..], &more].concat());
    alone.saves(&id, 1);
    alone.takes_back();
    alone.looks(&id);
    alone.begins_again(2);
    alone.saves(&id, 2);
    alone.takes_back();
    alone.looks(&id);
    alone.begins_again(3);
    let numbers: Vec<_> = alone.began();
    let numbers: Vec<_> = numbers
        .iter()
        .map(|line| line.rsplit(' ').next().expect("a number"))
        .collect();
    assert_eq!(numbers, ["0", "1", "2"]);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    // Each one found what the ones before it had written.
    assert_eq!(
        alone.output(&id),
        "began at 0\nbegan at 1\n1\nbegan at 2\n1\n2\n"
    );
    assert_eq!(alone.computer.cloud().starts(), 3);
    alone.is_over();
}

/// Without a bucket the saves come here while this computer is on.
#[test]
fn it_goes_on_from_a_save_on_this_computer() {
    let alone = Alone::new();
    let id = alone.start(&[&GOES_ON[..], &["--save", "work", "--end"]].concat());
    alone.computer.cloud().pass_time(PAUSE);
    let shown = alone.looks(&id);
    assert_eq!(shown["saves"][0]["place"], "here", "{shown}");
    alone.takes_back();
    alone.looks(&id);
    alone.begins_again(2);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    assert_eq!(alone.output(&id), "began at 0\nbegan at 1\n1\n");
    alone.is_over();
}

/// Nobody can say whether it had ended, so it does not begin a second time, although it may go on.
#[test]
fn one_that_nobody_saw_until_its_server_went_is_lost_and_not_begun_again() {
    let alone = Alone::new();
    let id = alone.start(&[&GOES_ON[..], &["--end"]].concat());
    alone.show(&id);
    // Longer than a look can be late, and nobody looked.
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(40));
    alone.takes_back();
    let (code, answer) = alone.waits(&id);
    assert_eq!(code, i32::from(Cause::JobLost.exit_code()), "{answer}");
    let message = answer["error"]["message"].as_str().expect("text");
    assert!(
        message.contains("nobody knows whether it had ended"),
        "{message}"
    );
    assert_eq!(alone.computer.cloud().starts(), 1);
    assert_eq!(alone.began().len(), 1);
    alone.is_over();
}

/// A person who ends the server did not ask for another one.
#[test]
fn a_server_that_a_person_ends_is_made_good_by_none() {
    let alone = Alone::new();
    let id = alone.start(&GOES_ON);
    alone.show(&id);
    alone.computer.result(&["down", "demo"]);
    alone.computer.a_while_later();
    assert_eq!(alone.waits(&id).0, 58);
    assert_eq!(alone.computer.cloud().starts(), 1);
    alone.is_over();
}

#[test]
fn it_goes_on_when_its_server_reaches_its_own_end_until_its_whole_time_is_over() {
    let alone = Alone::new();
    let more = ["--for", "1h", "--within", "2h", "--max-usd", "4", "--end"];
    let id = alone.start(&more);
    let nearly = SignedDuration::from_mins(58);
    alone.computer.cloud().pass_time(nearly);
    alone.looks(&id);
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(2));
    assert_eq!(alone.state(&id), "running");
    alone.begins_again(2);
    alone.computer.cloud().pass_time(nearly);
    alone.looks(&id);
    alone
        .computer
        .cloud()
        .pass_time(SignedDuration::from_mins(2));
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "out-of-time", "{shown}");
    assert_eq!(alone.computer.cloud().starts(), 2);
    assert_eq!(alone.waits(&id).0, 58);
    alone.is_over();
}

/// What the servers before have cost counts at their price on demand, and all of them have one most.
#[test]
fn the_most_holds_for_all_of_its_servers_together() {
    let alone = Alone::new();
    // Four hours on demand cost 1.44, so there is room for the first server and for a little more.
    let more = ["--capacity", "spot", "--within", "12h", "--max-usd", "1.5"];
    let id = alone.start(&more);
    let cloud = alone.computer.cloud();
    for _ in 0..3 {
        cloud.pass_time(SignedDuration::from_mins(20));
        alone.looks(&id);
    }
    alone.takes_back();
    let shown = alone.looks(&id);
    // One hour of it is spent, so no server of four hours fits any more.
    assert_eq!(shown["job"]["state"], "out-of-money", "{shown}");
    assert_eq!(cloud.starts(), 1);
    alone.is_over();
}

/// Caps are read again before each server, and so is the project's own file.
#[test]
fn a_cap_that_was_lowered_meanwhile_stops_the_next_server() {
    let alone = Alone::new();
    let id = alone.start(&GOES_ON);
    alone.show(&id);
    write_config(&alone.computer, &CONFIG.replace("day = 10", "day = 1"));
    alone.takes_back();
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "out-of-money", "{shown}");
    let why = shown["job"]["why"].as_str().expect("text");
    assert!(why.contains("the cap of $1.00"), "{why}");
    assert_eq!(alone.computer.cloud().starts(), 1);
    alone.is_over();
}

#[test]
fn a_project_that_may_not_start_any_more_gets_no_next_server() {
    let alone = Alone::new();
    let id = alone.start(&GOES_ON);
    alone.show(&id);
    alone.computer.project(&PROJECT.replace("fake", "aws"));
    alone.takes_back();
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "waiting", "{shown}");
    assert_ne!(shown["job"]["problem"], json!(null));
    assert_eq!(alone.computer.cloud().starts(), 1);
    // Once it may again, the job goes on.
    alone.computer.project(PROJECT);
    alone.computer.cloud().pass_time(PAUSE);
    assert_eq!(alone.state(&id), "running");
    alone.computer.result(&["jobs", "stop", &id]);
}

#[test]
fn after_three_failed_starts_in_a_row_it_stops_and_says_so() {
    let alone = Alone::new();
    let id = alone.start(&GOES_ON);
    alone.show(&id);
    alone.computer.cloud().run_out_of_spot(false);
    alone.takes_back();
    assert_eq!(alone.state(&id), "waiting");
    // Nobody asks again before the pause is over.
    let asked = alone.computer.cloud().calls(Operation::Start);
    assert_eq!(alone.state(&id), "waiting");
    assert_eq!(alone.computer.cloud().calls(Operation::Start), asked);
    alone.computer.cloud().pass_time(PAUSE);
    assert_eq!(alone.state(&id), "waiting");
    alone.computer.cloud().pass_time(PAUSE * 2);
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "no-server", "{shown}");
    let why = shown["job"]["why"].as_str().expect("text");
    assert!(why.starts_with("3 starts in a row gave none"), "{why}");
    let (code, _) = alone.waits(&id);
    assert_eq!(code, 58);
    alone.is_over();
}

/// A provider that cannot be reached has said no to nothing.
#[test]
fn a_computer_without_a_network_uses_up_no_try() {
    let alone = Alone::new();
    let id = alone.start(&GOES_ON);
    alone.show(&id);
    alone.takes_back();
    let cloud = alone.computer.cloud();
    for _ in 0..5 {
        cloud.make_trouble(Operation::Start, Trouble::Offline);
        assert_eq!(alone.state(&id), "waiting");
        cloud.pass_time(SignedDuration::from_mins(1));
    }
    cloud.forget_troubles();
    cloud.pass_time(SignedDuration::from_mins(1));
    let shown = alone.looks(&id);
    assert_eq!(shown["job"]["state"], "running", "{shown}");
    assert_eq!(shown["job"]["again"]["failed"], 0);
    assert_eq!(alone.servers().len(), 1);
    alone.computer.result(&["jobs", "stop", &id]);
}

/// The answer to the start of the next server is lost, so the same is asked again and no second one starts.
#[test]
fn a_lost_answer_leads_to_no_second_server() {
    let alone = Alone::new();
    let id = alone.start(&[&GOES_ON[..], &["--end"]].concat());
    alone.show(&id);
    let cloud = alone.computer.cloud();
    cloud.make_trouble(Operation::Start, Trouble::LostAnswer);
    alone.takes_back();
    for _ in 0..4 {
        alone.looks(&id);
        assert!(alone.servers().len() <= 1);
        cloud.pass_time(SignedDuration::from_mins(1));
    }
    assert_eq!(alone.state(&id), "running");
    assert_eq!(alone.servers().len(), 1);
    alone.begins_again(2);
    alone.lets_it_end();
    assert_eq!(alone.waits(&id).0, 3);
    alone.is_over();
}

/// With `any` it tries spot first, and stops trying once two in a row were taken back.
#[test]
fn any_asks_for_one_on_demand_after_two_that_were_taken_back() {
    let alone = Alone::new();
    let more = ["--capacity", "any", "--within", "12h", "--max-usd", "6"];
    let id = alone.start(&more);
    for times in 1..=2 {
        alone.begins_again(times);
        alone.looks(&id);
        alone.takes_back();
        alone.looks(&id);
    }
    alone.begins_again(3);
    let lost = alone.show(&id)["lost"].as_array().expect("a list").clone();
    let lost: Vec<_> = lost.iter().map(|one| one["ended_how"].clone()).collect();
    assert_eq!(lost, ["taken-back", "taken-back"]);
    let runs = alone.computer.result(&["ps"]);
    assert_eq!(runs["servers"][0]["capacity"], "on-demand", "{runs}");
    alone.computer.result(&["jobs", "stop", &id]);
}

/// Something of the job is due to end before the next server starts, and that end goes first.
#[test]
fn an_end_that_is_due_goes_before_the_next_server() {
    let alone = Alone::new();
    let cloud = alone.computer.cloud();
    let id = alone.start(&GOES_ON);
    // Another server, whose own end does not work.
    let other = alone.computer.up("other", &["--for", "1h"]);
    alone.show(&id);
    let servers = cloud.held();
    let its = |id: &str| {
        let mut all = servers.iter();
        let one = all.find(|one| one.tag.as_ref().is_some_and(|tag| tag.as_str() == id));
        one.expect("there").id.clone()
    };
    cloud.break_timer(&its(&other));
    for _ in 0..3 {
        cloud.pass_time(SignedDuration::from_mins(25));
        alone.looks(&id);
    }
    let first = alone.servers();
    let mine = first.iter().find(|one| **one != its(&other));
    cloud.take_back(mine.expect("its server"));
    cloud.make_trouble(Operation::Start, Trouble::Offline);
    alone.looks(&id);
    assert!(
        !alone.servers().contains(&its(&other)),
        "it ended although no start worked"
    );
    alone.computer.result(&["jobs", "stop", &id]);
    alone.is_over();
}
