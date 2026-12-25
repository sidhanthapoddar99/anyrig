//! The command line, a page and the terminal UI go one way: the same words bring about the same.

use anyrig_base::home::Home;
use anyrig_fake::{Operation, Trouble};
use anyrig_store::Store;
use jiff::{SignedDuration, Timestamp};
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, wait},
    pty::Pty,
    served::Served,
};

const SIZE: (u16, u16) = (120, 40);
const DOWN: &str = "\x1b[B";
const END: &str = "\x1b[F";
const ENTER: &str = "\r";
const ESC: &str = "\x1b";
const SHIFT_TAB: &str = "\x1b[Z";
const CTRL_C: &str = "\x03";

/// A computer whose cloud has this time, because the terminal UI counts the time left by the real one.
fn computer(now: Timestamp) -> Computer {
    let computer = Computer::ready();
    let cloud = computer.cloud();
    cloud.pass_time(now.duration_since("2026-01-01T00:00:00Z".parse().expect("a time")));
    computer
}

/// The record of its only server, without what is made anew for each one.
fn record(computer: &Computer) -> Value {
    let home = Home::at(&computer.home()).expect("a home");
    let records = Store::open(&home).and_then(|store| store.list(false));
    let records = records.expect("read").sound.into_iter();
    let records = records.map(|one| serde_json::to_value(one).expect("JSON"));
    let mut servers: Vec<_> = records.filter(|one| one["kind"] == "server").collect();
    assert_eq!(servers.len(), 1, "{servers:?}");
    let mut server = servers.remove(0);
    for its in ["id", "owner", "requester"] {
        assert!(server[its].take().is_string(), "{its}");
    }
    for its in ["provider_id", "parts"] {
        assert!(!server["body"][its].take().is_null(), "{its}");
    }
    // Each face makes its own key, and the command line needs none.
    if let Some(body) = server["body"].as_object_mut() {
        body.remove("request");
    }
    server
}

/// The records after the start, the extension and the end, and what the provider asks for by then.
type Life = [(Value, u64); 3];

/// How it stands now. Half an hour goes by after it.
fn after(computer: &Computer) -> (Value, u64) {
    let now = (record(computer), computer.cloud().bill().micros());
    computer.cloud().pass_time(SignedDuration::from_mins(30));
    now
}

fn by_words(computer: &Computer) -> Life {
    let up = "up --type t3.small --for 2h --name demo --project weave --label run=7";
    computer.result(&up.split(' ').collect::<Vec<_>>());
    let started = after(computer);
    computer.result(&["extend", "demo", "--for", "1h"]);
    let longer = after(computer);
    computer.result(&["down", "demo"]);
    [started, longer, after(computer)]
}

fn by_a_page(computer: &Computer) -> Life {
    let served = Served::at(computer, "none");
    let done = |key: &str| {
        let job = served.result(key);
        assert_eq!(job["state"], "done", "{job}");
        job["servers"][0].clone()
    };
    let form = json!({
        "server_type": "t3.small", "time": "2h", "name": "demo", "project": "weave", "labels": "run=7",
    });
    let quote = served.act("/api/start/quote", &form)["result"].take();
    served.act(
        "/api/start",
        &json!({"key": "a", "form": form, "most": quote["most"], "project": quote["project"]}),
    );
    let id = done("a");
    let started = after(computer);
    let ask = json!({"id": id, "time": "1h"});
    let quote = served.act("/api/extend/quote", &ask)["result"].take();
    let ask = json!({"key": "b", "id": id, "end": quote["end"], "most": quote["most"]});
    served.act("/api/extend", &ask);
    done("b");
    let longer = after(computer);
    served.act(
        "/api/end",
        &json!({"key": "c", "ids": [id], "typed": "demo"}),
    );
    done("c");
    [started, longer, after(computer)]
}

/// The terminal UI on the form, which it has filled in, up to its question.
fn asks_to_start(computer: &Computer) -> Pty {
    let pty = Pty::start(&computer.command(&["tui", "servers/start"]), SIZE, true);
    // Its version comes with the first numbers, however old a busy computer lets those become.
    pty.wait_for(crate::VERSION, 0);
    let words = |text: &str| format!("{ENTER}{text}{ENTER}");
    let typed = [
        DOWN.to_owned(),
        words("t3.small"),
        DOWN.repeat(5),
        words("2h"),
        // Past what it sends to the internet.
        DOWN.to_owned(),
        words("demo"),
        words("weave"),
        words("run=7"),
    ];
    pty.write(&typed.concat());
    // Where a screen has a space already it draws none, so only a single word can be waited for.
    let priced = pty.wait_for("$9.28", 0);
    pty.write(&[END, ENTER].concat());
    pty.wait_for("yes,", priced);
    pty
}

fn by_the_terminal(computer: &Computer) -> Life {
    let mut pty = asks_to_start(computer);
    let mut at = pty.now();
    pty.write("y");
    // What to type once these words are there.
    let mut then = |words: &str, keys: &str| {
        at = pty.wait_for(words, at);
        pty.write(keys);
    };
    then("proved", ESC);
    let started = after(computer);
    then("made", &SHIFT_TAB.repeat(2));
    // The page of the form says the name too, so only the state tells that the list is there.
    then("running", "e1h");
    then("$1.08", ENTER);
    then("yes,", "y");
    then("proved", ESC);
    let longer = after(computer);
    then("demo", "x");
    then("whole", "demo");
    then("now", ENTER);
    // The start and the extension are done too, and their lines may be drawn again. Only an end that is over has
    // a frame with what came of it.
    then("came", "q");
    assert!(pty.ended().success());
    pty.given_back();
    [started, longer, after(computer)]
}

#[test]
fn the_same_life_through_all_three_faces_leaves_the_same_record() {
    let now = Timestamp::now();
    let words = by_words(&computer(now));
    assert_eq!(
        words.each_ref().map(|(_, bill)| *bill),
        [0, 180_000, 360_000]
    );
    assert_eq!(by_a_page(&computer(now)), words);
    assert_eq!(by_the_terminal(&computer(now)), words);
}

/// A way to leave the terminal UI.
type Leave = fn(&mut Pty);

/// The server that it asked for does not answer yet.
#[test]
fn whoever_leaves_the_terminal_ui_leaves_no_server_behind() {
    let ways: [(&str, Leave); 4] = [
        ("Ctrl+C twice", |pty| {
            let from = pty.now();
            pty.write(CTRL_C);
            pty.wait_for("Leave", from);
            pty.write(CTRL_C);
        }),
        ("SIGTERM", |pty| pty.signal(Signal::TERM)),
        ("SIGHUP", |pty| pty.signal(Signal::HUP)),
        ("a closed window", Pty::close),
    ];
    for (way, leave) in ways {
        let computer = computer(Timestamp::now());
        let cloud = computer.cloud();
        cloud.make_trouble(Operation::Start, Trouble::Silent);
        let mut pty = asks_to_start(&computer);
        pty.write("y");
        wait("a server", || (cloud.left().len() == 1).then_some(()));
        leave(&mut pty);
        let status = pty.ended();
        assert_eq!(cloud.left(), [], "{way}");
        assert_eq!(computer.result(&["ps"])["open_servers"], 0, "{way}");
        // To a window that is gone nothing can be written, and that is all that is wrong.
        if way != "a closed window" {
            assert!(status.success(), "{way}");
            let said = pty.given_back();
            assert!(
                said.contains("What was started is ended first"),
                "{way}: {said}"
            );
        }
    }
}
