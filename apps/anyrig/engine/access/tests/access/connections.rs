//! One connection for everything, and what happens when it is not what it should be.

use std::{
    fs,
    io::{Read, pipe},
    process::Command,
    time::{Duration, Instant},
};

use anyrig_access::{Access, Ends, LIMITS, boot};
use anyrig_base::{clock::Clock, random, stop::Asked};
use anyrig_fake::Trouble;
use anyrig_provider_contract::{Keys, Order, Provider};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;

use crate::rig::{Heard, Rig};

/// Runs all of these at once.
async fn together<T>(all: impl Iterator<Item = impl Future<Output = T>>) -> Vec<T> {
    let mut all: Vec<_> = all.map(|one| (Box::pin(one), None)).collect();
    std::future::poll_fn(|cx| {
        for (work, done) in &mut all {
            if done.is_none()
                && let std::task::Poll::Ready(result) = work.as_mut().poll(cx)
            {
                *done = Some(result);
            }
        }
        if all.iter().all(|(_, done)| done.is_some()) {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    all.into_iter().filter_map(|(_, done)| done).collect()
}

#[tokio::test]
async fn everything_goes_over_one_connection() {
    let rig = Rig::new().await;
    // Also the first ones, which all find none open.
    let words = ["echo", "hello"];
    let runs = together((0..6).map(|_| rig.run(&words))).await;
    assert_eq!(runs, vec![(0, "hello\n".to_owned(), String::new()); 6]);
    rig.run(&words).await;
    assert_eq!(rig.doors.taken(), 1);
    let socket = rig.home.keys(&rig.record.id).join("socket");
    assert!(socket.exists());
    rig.access().forget().await.expect("deleted");
    assert!(!socket.exists());
}

/// A server takes ten sessions over one connection, and refuses the next.
#[tokio::test]
async fn more_commands_than_a_connection_takes_still_run() {
    let rig = Rig::new().await;
    // Each one stays until all of them are there.
    let here = rig.home.root().join("here").display().to_string();
    let script = format!(
        "echo >>'{here}'; while [ $(wc -l <'{here}') -lt 14 ]; do sleep 0.05; done; echo hello"
    );
    let words = ["sh", "-c", &script];
    let runs = together((0..14).map(|_| rig.run(&words))).await;
    assert_eq!(runs, vec![(0, "hello\n".to_owned(), String::new()); 14]);
    assert!(rig.doors.taken() > 1, "{}", rig.doors.taken());
}

#[tokio::test]
async fn a_dead_connection_is_replaced() {
    let rig = Rig::new().await;
    let words = ["echo", "hello"];
    rig.run(&words).await;
    rig.doors.cut();
    assert_eq!(rig.run(&words).await.1, "hello\n");

    // The ssh that kept it open is killed, and leaves its socket behind.
    let folder = rig.home.keys(&rig.record.id);
    let mut check = Command::new("ssh");
    check.args(["-F", "ssh-config", "-O", "check", "server"]);
    let said = check.current_dir(&folder).output().expect("ssh starts");
    let said = String::from_utf8_lossy(&said.stderr).into_owned();
    let process = said.split_once("pid=").expect(&said).1;
    let process = process.split(')').next().expect("a number");
    let killed = Command::new("kill").args(["-KILL", process]).status();
    assert!(killed.expect("kill starts").success());
    assert!(folder.join("socket").exists());
    assert_eq!(rig.run(&words).await.1, "hello\n");
    assert_eq!(rig.doors.taken(), 3);
}

#[tokio::test]
async fn a_connection_that_went_silent_is_replaced() {
    let rig = Rig::new().await;
    let words = ["echo", "hello"];
    rig.run(&words).await;
    rig.doors.freeze();
    let from = Instant::now();
    assert_eq!(rig.run(&words).await.1, "hello\n");
    assert!(from.elapsed() < Duration::from_secs(5));
    assert_eq!(rig.doors.taken(), 2);
}

#[tokio::test]
async fn a_server_that_never_says_a_word_is_given_up() {
    let rig = Rig::with(Some(Trouble::Silent)).await;
    let from = Instant::now();
    let refusal = rig.try_run(&["true"]).await.expect_err("no answer");
    assert_eq!(refusal.cause, Cause::NoConnection, "{refusal:?}");
    assert!(from.elapsed() < Duration::from_secs(12));
    assert_eq!(rig.runs(), []);
}

/// The server is gone, and another one has its address now. It even takes the same login, so only its host
/// key tells the two apart.
#[tokio::test]
async fn another_server_at_the_address_is_never_used() {
    let rig = Rig::new().await;
    rig.run(&["true"]).await;
    let server = rig.record.server().expect("a server");
    let id = server.provider_id.as_deref().expect("its ID");
    let before = rig.fake.address(id).await.expect("asked");
    rig.fake.end_in_console(id);
    let stranger = random::record_id(rig.fake.now()).expect("an ID");
    let made = Access::new(&rig.home, &stranger, LIMITS).make_keys().await;
    let keys = Keys {
        login: rig.login.clone(),
        host: made.expect("keys").host,
    };
    let other = Order {
        tag: stranger.clone(),
        name: "other".to_owned(),
        project: None,
        server_type: server.server_type.clone(),
        region: server.region.clone(),
        capacity: server.capacity,
        end: server.reserved_end,
        boot: boot(&stranger, &keys, None, false),
        keys,
        wishes: anyrig_provider_contract::Wishes::default(),
    };
    let other = rig.fake.start(&other).await.expect("started");
    // The connection went with its server.
    rig.doors.cut();
    assert_eq!(rig.fake.address(&other.id).await.expect("asked"), before);
    let runs = rig.runs().len();
    let refusal = rig.try_run(&["true"]).await.expect_err("another server");
    assert_eq!(refusal.cause, Cause::HostKey, "{refusal:?}");
    assert_eq!(rig.runs().len(), runs);
}

#[tokio::test]
async fn a_connection_cut_in_the_middle_is_no_end_of_the_command() {
    let rig = Rig::new().await;
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let (words, asked) = (
        ["sh", "-c", "echo before; sleep 100; echo after"],
        Asked::default(),
    );
    let cut = async {
        out.hears("before\n").await;
        rig.doors.cut();
    };
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), cut);
    let refusal = ran.expect_err("nobody saw its end");
    assert_eq!(refusal.cause, Cause::ConnectionLost);
    assert!(
        refusal.message.contains("may still run there"),
        "{refusal:?}"
    );
    let (record, run) = rig.runs().remove(0);
    assert_eq!(run.exit_code, None);
    assert!(run.ended_at.is_some());
    let kept = fs::read_to_string(rig.home.stdout(&record.id));
    assert_eq!(kept.expect("kept"), "before\n");

    // The server's own end is another story than a broken cable.
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let end = async {
        out.hears("before\n").await;
        rig.fake.pass_time(SignedDuration::from_hours(3));
        rig.doors.cut();
    };
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), end);
    let refusal = ran.expect_err("nobody saw its end");
    assert_eq!(refusal.cause, Cause::ConnectionLost);
    assert!(refusal.message.contains("to end by itself"), "{refusal:?}");
}

/// Nobody reads the output any more, so the command's own code cannot come either. That is still no reason
/// to take the code of a broken connection for it.
#[tokio::test]
async fn a_connection_cut_after_the_reader_left_is_no_end_either() {
    let rig = Rig::new().await;
    let (mut from, to) = pipe().expect("a pipe");
    let ends = Ends {
        out: Some(Box::new(to)),
        ..Ends::default()
    };
    let script = "trap '' PIPE; echo up; while sleep 0.05; do echo more; done";
    let (words, asked) = (["sh", "-c", script], Asked::default());
    let cut = async {
        while rig.runs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let mut up = [0; 3];
        from.read_exact(&mut up).expect("it is up");
        drop(from);
        tokio::time::sleep(Duration::from_millis(400)).await;
        rig.doors.cut();
    };
    let (ran, ()) = tokio::join!(rig.run_with(&words, None, ends, &asked), cut);
    let refusal = ran.expect_err("nobody saw its end");
    assert_eq!(refusal.cause, Cause::ConnectionLost);
}
