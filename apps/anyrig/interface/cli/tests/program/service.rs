//! The background service: that there is one, that it finishes what others have left, that nothing depends on
//! it, and that it goes.

mod beside;
mod jobs;

use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    thread,
    time::Duration,
};

use anyrig_base::{home::Home, lock::Lock};
use anyrig_fake::Operation;
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::{
    computer::{Computer, replace, text, wait},
    pty::Pty,
};

const UP: [&str; 6] = ["up", "--type", "t3.small", "--name", "demo", "--yes"];

/// The steps of a clean-up.
const CLEAN_UP: [&str; 5] = [
    "end.recorded",
    "end.asked",
    "end.gone",
    "end.closed",
    "end.key-deleted",
];

fn log(computer: &Computer) -> String {
    fs::read_to_string(computer.home().join("service/log")).unwrap_or_default()
}

fn times(computer: &Computer, words: &str) -> usize {
    let log = log(computer);
    log.lines().filter(|line| line.ends_with(words)).count()
}

fn runs(computer: &Computer) -> bool {
    computer.result(&["service"])["runs"] == true
}

/// The process ID of the service, once it says one.
fn process(computer: &Computer) -> u64 {
    wait("the service", || {
        computer.result(&["service"])["process"].as_u64()
    })
}

fn kill(computer: &Computer) {
    for id in computer.services() {
        let id = Pid::from_raw(i32::try_from(id).expect("an ID")).expect("an ID");
        let _ = kill_process(id, Signal::KILL);
    }
    wait("its end", || computer.services().is_empty().then_some(()));
}

/// Waits until nothing is open, without a command that could clean up itself.
#[track_caller]
fn is_all_gone(computer: &Computer, what: &str) {
    wait(what, || {
        let is_over = computer.result(&["ps"])["open_servers"] == 0;
        let mut keys = fs::read_dir(computer.home().join("keys")).expect("a folder");
        (is_over && computer.cloud().left().is_empty() && keys.next().is_none()).then_some(())
    });
    assert_eq!(computer.cloud().bill(), computer.cloud().bill_of("weave"));
}

#[test]
fn a_program_for_tests_starts_no_service_by_itself() {
    let computer = Computer::ready();
    computer.up("demo", &[]);
    computer.refused(&["service", "start"], Cause::Unsupported);
    computer.refused(&["web"], Cause::Unsupported);
    assert!(!runs(&computer));
    assert_eq!(computer.services(), [0_u32; 0]);
    assert!(!computer.home().join("service/state.json").exists());
    let said = computer.run(&["service"]);
    assert!(text(&said.stdout).contains("It has not run here yet"));
    let status = computer.result(&["service"]);
    assert_eq!(status["note"], Value::Null, "that is for the pages");
}

#[test]
fn the_service_ends_with_the_test_that_started_it() {
    let mut computer = Computer::watched();
    computer.up("demo", &[]);
    process(&computer);
    assert_eq!(computer.services().len(), 1);
    // Nothing is told to it, as when the test was killed.
    computer.tether = None;
    wait("its end", || computer.services().is_empty().then_some(()));
    assert_eq!(times(&computer, "It was stopped"), 0);
    assert_eq!(computer.cloud().left().len(), 1, "its server stands");
}

#[test]
fn twenty_starts_at_once_make_one_service() {
    let computer = Computer::watched();
    computer.up("demo", &[]);
    computer.result(&["service", "stop"]);
    let before = times(&computer, "It started");
    let ids: BTreeSet<_> = thread::scope(|scope| {
        let asks: Vec<_> = (0..20)
            .map(|_| scope.spawn(|| computer.result(&["service", "start"])["process"].as_u64()))
            .collect();
        let ids = asks.into_iter().map(|ask| ask.join().expect("no panic"));
        ids.flatten().collect()
    });
    let one = process(&computer);
    assert!(
        ids.iter().all(|id| *id == one),
        "{ids:?} and not only {one}"
    );
    wait("the others to go", || {
        (computer.services().len() == 1).then_some(())
    });
    assert_eq!(times(&computer, "It started"), before + 1);
}

/// It is there while a server is, and nothing has to be done for either.
#[test]
fn it_comes_with_the_first_server_and_goes_after_the_last() {
    let mut computer = Computer::watched();
    computer.lingers = 1;
    computer.result(&["ps"]);
    assert_eq!(computer.services(), [0_u32; 0], "a look starts none");
    let id = computer.up("demo", &["--for", "2h"]);
    let first = process(&computer);
    let shown = computer.result(&["service"]);
    assert_eq!(shown["work"][0]["title"], "Watch the open servers");
    // It came before the server did, and it does not wait for its next round.
    wait("a look at the new server", || {
        let says = computer.result(&["service"])["work"][0]["says"].take();
        (says == "All stand as recorded").then_some(())
    });
    // Longer than it stays without a server.
    thread::sleep(Duration::from_secs(3));
    assert_eq!(process(&computer), first);

    // It leaves the terminal that it was started from, and holds no port.
    if cfg!(target_os = "linux") {
        let stat = fs::read_to_string(format!("/proc/{first}/stat")).expect("it runs");
        let after = stat.rsplit_once(") ").expect("a name").1;
        let words: Vec<_> = after.split(' ').collect();
        assert_ne!(words[1], std::process::id().to_string(), "no child of ours");
        assert_eq!(words[4], "0", "no terminal");
        assert_eq!(ports(first), 0);
    }

    // The server ends by itself, and nobody runs a command.
    computer.cloud().pass_time(SignedDuration::from_mins(121));
    wait("its own end", || {
        (computer.result(&["service"])["ended_at"] != Value::Null).then_some(())
    });
    let said = log(&computer);
    assert!(
        said.contains(&format!("Server {id} had ended by itself")),
        "{said}"
    );
    assert_eq!(
        times(&computer, "because there was nothing left to watch"),
        1
    );
    is_all_gone(&computer, "the server");
    let past = computer.result(&["history"]);
    assert_eq!(
        past["servers"][0]["cost_so_far"], 720_000,
        "two hours and no more"
    );
}

/// How many ports it listens at.
fn ports(process: u64) -> usize {
    let mut own = BTreeSet::new();
    for file in fs::read_dir(format!("/proc/{process}/fd")).expect("it runs") {
        let to = fs::read_link(file.expect("a file").path()).unwrap_or_default();
        let to = to.display().to_string();
        own.extend(
            to.strip_prefix("socket:[")
                .map(|id| id.trim_end_matches(']').to_owned()),
        );
    }
    let tables = ["tcp", "tcp6"].map(|table| fs::read_to_string(format!("/proc/net/{table}")));
    let lines = tables.iter().flatten().flat_map(|table| table.lines());
    let listening = lines.filter(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        words.get(3) == Some(&"0A") && words.get(9).is_some_and(|id| own.contains(*id))
    });
    listening.count()
}

#[test]
fn an_end_that_does_not_come_is_made_up_for_while_nobody_is_there() {
    let computer = Computer::watched();
    let id = computer.up("demo", &["--for", "2h"]);
    let cloud = computer.cloud();
    cloud.break_timer(&cloud.left()[0].id);
    cloud.pass_time(SignedDuration::from_mins(121));
    process(&computer);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(cloud.left().len(), 1, "it may still be on its way");
    cloud.pass_time(SignedDuration::from_mins(10));
    is_all_gone(&computer, "the late server");
    let says = format!("Server {id} was left halfway, or its own end did not come");
    wait("a line in the log", || {
        log(&computer).contains(&says).then_some(())
    });
}

/// Whatever a killed program leaves, the service finishes it, and nobody runs another command.
#[test]
fn what_a_killed_program_leaves_is_finished_while_nobody_is_there() {
    for step in [
        "start.recorded",
        "start.proof-written",
        "start.keys-made",
        "start.asked",
        "start.id-written",
        "start.pending",
        "start.answered",
        "start.marked",
    ] {
        let computer = Computer::watched();
        drop(computer.until(step, &UP));
        // Until then a server that the provider did not name yet could still come.
        computer.cloud().pass_time(SignedDuration::from_hours(5));
        is_all_gone(&computer, step);
    }
    for step in CLEAN_UP {
        let computer = Computer::watched();
        computer.up("demo", &[]);
        drop(computer.until(step, &["down", "demo", "--yes"]));
        is_all_gone(&computer, step);
    }
    // Whichever end the server has now, the record says the same after the next look.
    for step in ["extend.reserved", "extend.moved"] {
        let computer = Computer::watched();
        computer.up("demo", &["--for", "2h"]);
        drop(computer.until(step, &["extend", "demo", "--for", "1h", "--yes"]));
        computer.result(&["service", "start"]);
        let end = computer.cloud().end_of(&computer.cloud().left()[0].id);
        wait(step, || {
            let server = computer.result(&["ps"])["servers"][0].take();
            (server["proved_end"] == json!(end)).then_some(())
        });
    }
}

/// The service is killed at every step of a clean-up. The server is never without an end, and the next
/// service finishes the rest.
#[test]
fn a_kill_of_the_service_in_the_middle_of_a_clean_up_leaves_nothing() {
    for step in CLEAN_UP {
        for is_late in [false, true] {
            let computer = Computer::watched();
            if is_late {
                computer.up("demo", &["--for", "2h"]);
                let cloud = computer.cloud();
                kill(&computer);
                cloud.break_timer(&cloud.left()[0].id);
                cloud.pass_time(SignedDuration::from_mins(140));
            } else {
                // The service that came with it must not be there to clean up.
                let paused = computer.until("start.pending", &UP);
                kill(&computer);
                drop(paused);
            }
            let words = ["service", "run"];
            let mut service = computer.will_wait("--default-signal=INT,HUP", step, &words);
            service.arrives();
            service.process.kill().expect("killed");
            service.process.wait().expect("ended");
            let left = computer.cloud().left();
            if ["end.recorded"].contains(&step) {
                assert_eq!(left.len(), 1, "{step}");
            }
            assert!(!runs(&computer), "{step}: a killed one does not run");
            computer.result(&["service", "start"]);
            is_all_gone(&computer, step);
        }
    }
}

#[test]
fn stopping_it_leaves_every_server_with_its_proved_end() {
    let computer = Computer::watched();
    computer.up("demo", &["--for", "2h"]);
    let cloud = computer.cloud();
    let id = cloud.left()[0].id.clone();
    let end = cloud.end_of(&id);
    assert!(end.is_some());
    process(&computer);
    let stopped = computer.result(&["service", "stop"]);
    assert_eq!(stopped["runs"], false);
    assert_eq!(stopped["says"], "It was stopped");
    assert_eq!(computer.services(), [0_u32; 0]);
    assert_eq!(cloud.end_of(&id), end);
    computer.result(&["service", "stop"]);

    // And after a kill it is the same.
    computer.result(&["service", "start"]);
    process(&computer);
    kill(&computer);
    assert_eq!(cloud.end_of(&id), end);
    let killed = computer.result(&["service"]);
    let says = killed["says"].as_str().expect("words");
    assert!(says.contains("killed"), "{killed}");

    // Its end comes without anybody.
    cloud.pass_time(SignedDuration::from_mins(121));
    assert_eq!(cloud.left(), []);
    assert_eq!(computer.services(), [0_u32; 0]);
}

#[test]
fn an_update_replaces_a_service_that_runs() {
    let computer = Computer::watched();
    computer.up("demo", &[]);
    let before = process(&computer);
    let page = computer.result(&["web"]);
    replace(&computer.program);
    wait("the new version", || {
        (times(&computer, "It started") == 2).then_some(())
    });
    assert_eq!(times(&computer, "It restarts on the new version"), 1);
    assert_eq!(
        process(&computer),
        before,
        "it took the place of the old one"
    );
    let shown = computer.result(&["service"]);
    assert_eq!(shown["page"], page["url"], "the page answers where it did");
    let port = u16::try_from(page["port"].as_u64().expect("a port")).expect("a port");
    assert!(crate::get(port, "/api/version").contains("200 OK"));
    assert_eq!(computer.services().len(), 1);
}

#[test]
fn a_service_goes_with_its_home_and_with_the_program() {
    let computer = Computer::watched();
    computer.result(&["service", "start"]);
    process(&computer);
    let kept = computer.result(&["uninstall", "--purge"]);
    assert_eq!(computer.services(), [0_u32; 0]);
    // Only the fake provider's own files, which no real home has.
    for file in kept["kept"].as_array().expect("a list") {
        let file = file.as_str().expect("a path");
        assert!(file.contains("/home/fake-"), "{file}");
    }

    // Somebody deletes the folder by hand. It ends in good order and makes no part of it again.
    let computer = Computer::watched();
    computer.result(&["status"]);
    let mut service = computer.command(&["service", "run"]).spawn();
    let service = service.as_mut().expect("it starts");
    process(&computer);
    // It may just be writing there.
    wait("an empty place", || {
        fs::remove_dir_all(computer.home()).ok()
    });
    let status = wait("its end", || service.try_wait().expect("asked"));
    assert!(status.success(), "{status}");
    assert!(!computer.home().exists());
}

/// Answers as a service of another version does, and gives what it was asked.
fn stands_in(computer: &Computer, version: &str, until: &str) -> thread::JoinHandle<Vec<String>> {
    let home = Home::at(&computer.home()).expect("a home");
    let lock = Lock::try_take(&home.lock("service")).expect("asked");
    let lock = lock.expect("no service runs");
    let socket = home.service_socket();
    let line = UnixListener::bind(&socket).expect("a socket");
    let said = json!({"Ok": {"version": version, "process": 1}});
    let until = until.to_owned();
    thread::spawn(move || {
        let mut asks = Vec::new();
        while !asks.iter().any(|ask: &String| ask.contains(&until)) {
            let (mut its, _) = line.accept().expect("somebody");
            let mut ask = String::new();
            BufReader::new(&its).read_line(&mut ask).expect("a line");
            asks.push(ask);
            writeln!(its, "{said}").expect("answered");
        }
        fs::remove_file(socket).expect("deleted");
        drop(lock);
        asks
    })
}

#[test]
fn a_newer_program_takes_the_place_of_an_older_service_and_never_the_other_way_round() {
    let computer = Computer::watched();
    computer.result(&["status"]);
    let older = stands_in(&computer, "0.0.0-0", "stop");
    computer.result(&["service", "start"]);
    wait("the end of the older one", || {
        older.is_finished().then_some(())
    });
    let asks = older.join().expect("no panic");
    assert!(asks[0].contains("hello"), "{asks:?}");
    assert_ne!(process(&computer), 1);
    assert_eq!(computer.services().len(), 1);

    let computer = Computer::watched();
    computer.result(&["status"]);
    let newer = stands_in(&computer, "99.0.0", "look");
    computer.result(&["service", "start"]);
    let asks = newer.join().expect("no panic");
    assert!(!asks.iter().any(|ask| ask.contains("stop")), "{asks:?}");
    assert_eq!(times(&computer, "It started"), 0);
}

/// Closing a terminal ends what belongs to it, and the service belongs to none.
#[cfg(target_os = "linux")]
#[test]
fn it_belongs_to_no_terminal() {
    let computer = Computer::watched();
    let mut pty = Pty::start(&computer.command(&["service", "start"]), (120, 40), true);
    assert!(pty.ended().success(), "{}", pty.text());
    let id = process(&computer);
    let state = fs::read_to_string(format!("/proc/{id}/stat")).expect("its state");
    let (_, its) = state.rsplit_once(") ").expect("a name before it");
    let its: Vec<_> = its.split(' ').collect();
    assert_eq!(its[4], "0", "the number of its terminal: {state}");
    pty.close();
    computer.result(&["service", "start"]);
    assert_eq!(process(&computer), id);
}

/// A provider that says "too many requests" to every second call keeps no server alive.
#[test]
fn with_too_many_requests_every_server_still_ends() {
    for is_watched in [false, true] {
        let computer = if is_watched {
            Computer::watched()
        } else {
            Computer::ready()
        };
        let cloud = computer.cloud();
        computer.up("one", &["--for", "2h"]);
        computer.up("two", &["--for", "2h"]);
        cloud.be_crowded(2);
        for name in ["one", "two"] {
            let ended = computer.result(&["down", name]);
            assert_eq!(ended["servers"][0]["outcome"], "ended");
        }
        assert_eq!(cloud.left(), []);
        assert_eq!(computer.result(&["ps"])["open_servers"], 0);
    }
}

/// Three screens that ask at the same moment make one call.
#[test]
fn programs_that_ask_the_same_at_once_ask_once() {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.count();
    thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| assert_eq!(computer.result(&["types"])["types"][0]["price"], "$0.36/h"));
        }
    });
    assert_eq!(cloud.calls(Operation::Offers), 1);
    // A start asks for its price itself, whatever somebody saw a moment ago.
    cloud.raise_price();
    let started = computer.result(&["up", "--type", "t3.small"]);
    assert_eq!(started["price_per_hour"], 720_000);
}

#[test]
fn a_list_is_an_old_one_when_the_provider_asks_to_slow_down_and_says_so() {
    let computer = Computer::ready();
    computer.result(&["types"]);
    computer.result(&["ps", "--all"]);
    computer.a_while_later();
    computer.cloud().be_crowded(1);
    // The kept list is good for a day, so only somebody who wants a new one asks.
    let listed = computer.result(&["types", "--refresh"]);
    let asked = &listed["asked"][0];
    assert_eq!(asked["problem"]["cause"], "rate-limited", "{asked}");
    assert!(asked["age"].is_string(), "{asked}");
    assert_eq!(listed["types"][0]["price"], "$0.36/h");
    let says = "ago, because the provider asked anyrig to slow down";
    let everything = computer.result(&["ps", "--all"])["everything"][0].take();
    assert!(
        everything["old"]
            .as_str()
            .expect("it is old")
            .ends_with(says)
    );
    for (words, says) in [
        (&["types", "--refresh"][..], "so this list is "),
        (&["ps", "--all"], "work: an old list. This is from 1m"),
    ] {
        let said = computer.run(words);
        let said = text(&said.stdout);
        assert!(said.contains(says), "{said}");
    }
    // Money is never spent on an old price.
    computer.refused(&["up", "--type", "t3.small", "--yes"], Cause::RateLimited);
    assert_eq!(computer.cloud().starts(), 0);
}
