//! Code that runs in a session: how it ends, what it prints, and what is left of it.

use std::{
    fs,
    time::{Duration, Instant},
};

use anyrig_google_colab_stand_in::{Fault, Trouble};
use anyrig_provider_contract::{FailureKind, link::Outcome};
use jiff::SignedDuration;

use crate::rig::{Rig, run, until};

fn raised(name: &str, text: &str) -> Outcome {
    Outcome::Raised {
        name: name.to_owned(),
        text: text.to_owned(),
    }
}

#[tokio::test]
async fn code_ends_well_raises_or_dies() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let (outcome, said) = run(&*link, "print('a')\nprint('b', end='')").await;
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "a\nb")
    );
    let (outcome, said) = run(
        &*link,
        "print('a')\nraise ValueError('no \\x1b[31mred\\nline')",
    )
    .await;
    let error = raised("ValueError", "no red line");
    assert_eq!((outcome.expect("an answer"), said.as_str()), (error, "a\n"));
    let (outcome, said) = run(&*link, "import os\nprint('a')\nos._exit(3)").await;
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Died, "a\n")
    );
    // Each run had a kernel of its own, and none is left.
    assert_eq!(rig.stand_in.count("kernels.create"), 3);
    assert_eq!(rig.stand_in.kernels(&id), 0);
}

#[tokio::test]
async fn warnings_do_not_stand_between_the_lines() {
    let rig = Rig::new();
    let (_, link) = rig.session().await;
    let code = "import sys\nprint('a')\nprint('a warning', file=sys.stderr)\nprint('b')";
    let (outcome, said) = run(&*link, code).await;
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "a\nb\n")
    );
}

#[tokio::test]
async fn a_run_asks_as_jupyter_says() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    run(&*link, "print(1)").await.0.expect("an answer");
    let made = rig.stand_in.last("kernels.create");
    assert_eq!(made.json, serde_json::json!({ "name": "python3" }));
    let channels = rig.stand_in.last("channels");
    assert!(channels.host.contains(&id), "{}", channels.host);
    assert_eq!(channels.header("origin"), None);
    assert_eq!(channels.header("authorization"), None);
    assert!(channels.header("x-colab-runtime-proxy-token").is_some());
    let asked = rig.stand_in.last("execute_request").json;
    assert_eq!(asked["channel"], "shell");
    assert_eq!(asked["content"]["code"], "print(1)");
    for (field, value) in [
        ("silent", false),
        ("store_history", false),
        ("allow_stdin", false),
        ("stop_on_error", true),
    ] {
        assert_eq!(asked["content"][field], value, "{field}");
    }
    // The login of the account never goes to a session.
    for action in ["kernels.create", "channels", "kernels.delete"] {
        let asked = rig.stand_in.last(action);
        let has_login = asked
            .headers
            .iter()
            .any(|(_, value)| value.contains("account-token"));
        assert!(!has_login, "{action}");
    }
}

#[tokio::test]
async fn an_interrupt_ends_code_that_never_ends() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let code = "open('begun', 'w').close()\nwhile True: pass";
    let begun = rig.stand_in.files(&id).join("begun");
    let stop = async {
        until("the code runs", || begun.exists()).await;
        let since = Instant::now();
        link.interrupt().await.expect("stopped");
        since
    };
    let ((outcome, _), since) = tokio::join!(run(&*link, code), stop);
    assert_eq!(outcome.expect("an answer"), raised("KeyboardInterrupt", ""));
    assert!(since.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_new_token_is_asked_for_only_by_a_new_connection() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let code = "import os, time\nopen('begun', 'w').close()\nprint('a')\n\
                while not os.path.exists('on'): time.sleep(0.01)\nprint('b')";
    let files = rig.stand_in.files(&id);
    let meanwhile = async {
        until("the code runs", || files.join("begun").exists()).await;
        rig.stand_in.forget_session_tokens(&id);
        rig.clock.pass(SignedDuration::from_hours(2));
        fs::write(files.join("on"), "").expect("written");
    };
    let ((outcome, said), ()) = tokio::join!(run(&*link, code), meanwhile);
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "a\nb\n")
    );
    let before = rig.stand_in.last("kernels.create");
    run(&*link, "pass").await.0.expect("an answer");
    let after = rig.stand_in.last("kernels.create");
    let token = "x-colab-runtime-proxy-token";
    assert_ne!(before.header(token), after.header(token));
}

#[tokio::test]
async fn an_answer_to_somebody_else_changes_nothing() {
    let rig = Rig::new();
    let (_, link) = rig.session().await;
    rig.stand_in.next_run(Trouble::Foreign);
    let (outcome, said) = run(&*link, "print('a')").await;
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "a\n")
    );
}

#[tokio::test]
async fn a_cut_connection_is_never_an_end() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let files = rig.stand_in.files(&id);
    let code = "import os, time\nopen('begun', 'w').close()\n\
                while not os.path.exists('on'): time.sleep(0.01)\nopen('done', 'w').close()";
    let meanwhile = async {
        until("the code runs", || files.join("begun").exists()).await;
        rig.stand_in.cut(&id);
    };
    let ((outcome, _), ()) = tokio::join!(run(&*link, code), meanwhile);
    let failure = outcome.expect_err("cut");
    assert_eq!(failure.kind, FailureKind::NoAnswer);
    // The code goes on without the connection.
    fs::write(files.join("on"), "").expect("written");
    until("the code is done", || files.join("done").exists()).await;
    // Its kernel is still there, and the next run removes it.
    assert_eq!(rig.stand_in.kernels(&id), 1);
    run(&*link, "pass").await.0.expect("an answer");
    assert_eq!(rig.stand_in.kernels(&id), 0);
}

#[tokio::test]
async fn output_that_cannot_be_whole_is_a_failure() {
    let troubles = [
        Trouble::TooLarge,
        Trouble::Garbage,
        Trouble::Dropped,
        Trouble::CutAfter(4),
    ];
    for trouble in troubles {
        let rig = Rig::new();
        let (_, link) = rig.session().await;
        rig.stand_in.next_run(trouble.clone());
        let failure = run(&*link, "print('a')").await.0.expect_err("no answer");
        assert_eq!(
            failure.kind,
            FailureKind::NoAnswer,
            "{trouble:?}: {failure}"
        );
        assert!(!failure.message.contains("colab.dev"), "{failure}");
    }
}

#[tokio::test]
async fn a_new_session_is_waited_for() {
    let rig = Rig::new();
    rig.stand_in.next_is_cold(Duration::from_secs(1));
    let (_, link) = rig.session().await;
    let busy = Fault::Refuse {
        status: 503,
        word: "",
        reason: None,
        message: "not yet",
    };
    rig.stand_in.fail("kernels.create", busy.clone());
    rig.stand_in.fail("channels", busy);
    let (outcome, said) = run(&*link, "print('a')").await;
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "a\n")
    );
}

#[tokio::test]
async fn a_session_that_is_gone_is_not_waited_for() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    run(&*link, "pass").await.0.expect("an answer");
    rig.stand_in.take_away(&id);
    let since = Instant::now();
    let failure = run(&*link, "pass").await.0.expect_err("gone");
    // Nothing ran, so nobody may think that it did.
    assert_eq!(failure.kind, FailureKind::Unreachable, "{failure}");
    assert!(since.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "the machine tells a dead kernel by /proc, and real ones run Linux"
)]
async fn kernels_of_a_killed_anyrig_are_removed_and_no_others() {
    let rig = Rig::new();
    let (id, killed) = rig.session().await;
    let files = rig.stand_in.files(&id);
    fs::create_dir(files.join(".anyrig")).expect("made");
    rig.stand_in.next_run(Trouble::CutAfter(6));
    run(&*killed, "import time\nprint('a')\ntime.sleep(60)")
        .await
        .0
        .expect_err("cut");
    // Nobody tidies up any more, as after a kill.
    drop(killed);
    assert_eq!(rig.stand_in.kernels(&id), 1);
    // Another one is at work at the same moment.
    let other = rig.link(&id).await;
    let begun = files.join("begun");
    let code = "import os, time\nopen('begun', 'w').close()\n\
                while not os.path.exists('on'): time.sleep(0.01)\nprint('b')";
    let next = async {
        until("the code runs", || begun.exists()).await;
        run(&*rig.link(&id).await, "pass")
            .await
            .0
            .expect("an answer");
        fs::write(files.join("on"), "").expect("written");
    };
    let ((outcome, said), ()) = tokio::join!(run(&*other, code), next);
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "b\n")
    );
    assert_eq!(rig.stand_in.kernels(&id), 0);
    // The note about the dead one goes with the next run, and that one takes its own away.
    run(&*other, "pass").await.0.expect("an answer");
    let noted = fs::read_dir(files.join(".anyrig/kernels"))
        .expect("the list")
        .count();
    assert_eq!(noted, 0);
}

#[tokio::test]
async fn after_a_run_nothing_more_is_asked() {
    let rig = Rig::new();
    let (_, link) = rig.session().await;
    run(&*link, "pass").await.0.expect("an answer");
    let asked = rig.stand_in.asked().len();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(rig.stand_in.asked().len(), asked);
}
