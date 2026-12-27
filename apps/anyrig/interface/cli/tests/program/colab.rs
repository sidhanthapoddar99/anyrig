//! Google Colab through the real program, as a stand-in on this computer answers for it. Its sessions look into
//! `/proc`, so a Mac cannot play one.

mod beside;
mod jobs;
mod kept;
mod money;

use std::{fs, thread, time::Duration};

use anyrig_google_colab_stand_in::{Fault, Login, SharedClock, StandIn};
use anyrig_types::cause::Cause;
use jiff::SignedDuration;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, text, wait, write_config},
    pty::Pty,
};

const SIZE: (u16, u16) = (160, 50);

/// A computer with one account at Google Colab, which a person has signed in to.
struct Lab {
    computer: Computer,
    google: StandIn,
    clock: SharedClock,
}

impl Lab {
    fn new() -> Self {
        let computer = Computer::new();
        let client = computer.dir.path().join("client.json");
        StandIn::write_client(&client);
        let config = format!(
            "[defaults]\naccount = \"lab\"\n[accounts.lab]\nprovider = \"google-colab\"\nprofile = \"colab\"\n\
             client_file = \"{}\"\nregion = \"colab\"\n[caps]\nday = 10\n",
            client.display()
        );
        write_config(&computer, &config);
        computer.project("name = \"weave\"\nproviders = [\"google-colab\"]\n");
        let google = StandIn::open_shared(&computer.home());
        google.takes_only_folder(computer.dir.path().join("user/.config/gcloud-colab"));
        let clock = SharedClock::at(&computer.home());
        Self {
            computer,
            google,
            clock,
        }
    }

    fn up(&self) -> Value {
        let words = ["up", "--type", "t4", "--for", "2h", "--name", "demo"];
        self.computer.result(&words)
    }

    fn at_a_terminal(&self, words: &[&str]) -> Pty {
        Pty::start(&self.computer.command(words), SIZE, true)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        if !thread::panicking() {
            assert_eq!(self.google.sessions(), [] as [String; 0], "it runs on");
        }
    }
}

#[test]
fn a_whole_life() {
    let lab = Lab::new();
    let its = &lab.computer;
    // Nobody has signed in yet, and only a person at a terminal can.
    lab.google.login(Login::None);
    let up = [
        "up", "--type", "t4", "--for", "2h", "--name", "demo", "--yes",
    ];
    let why = its.refused(&up, Cause::NoLogin);
    assert!(
        why["fix"]
            .as_str()
            .is_some_and(|fix| fix.contains("gcloud auth application-default login")),
        "{why}"
    );
    its.refused(&["login", "lab"], Cause::Usage);
    assert!(lab.at_a_terminal(&["login", "lab"]).ended().success());

    let started = lab.up();
    assert_eq!(started["outcome"], "started", "{started}");
    let session = lab.google.sessions().remove(0);
    let listed = its.result(&["ps"]);
    let server = &listed["servers"][0];
    assert_eq!(
        (&server["state"], &server["has_ssh"]),
        (&json!("proved"), &json!(false))
    );
    let price = server["price"].as_str().expect("a price");
    assert!(price.contains("compute units"), "{price}");

    fs::write(its.work().join("words"), "one two three\n").expect("written");
    its.result(&["push", "demo", "."]);
    let output = its.run(&[
        "exec",
        "demo",
        "--",
        "sh",
        "-c",
        "wc -w <words | tee count; exit 3",
    ]);
    assert_eq!(
        (output.status.code(), text(&output.stdout).trim()),
        (Some(3), "3")
    );
    its.result(&["pull", "demo", "count", "back"]);
    let back = fs::read_to_string(its.work().join("back")).expect("pulled");
    assert_eq!(back.trim(), "3");
    let shell = lab.at_a_terminal(&["ssh", "demo"]).ended();
    assert_eq!(
        shell.code(),
        Some(i32::from(Cause::Unsupported.exit_code()))
    );
    assert_eq!(lab.google.kernels(&session), 0, "nothing stays open there");

    let longer = its.result(&["extend", "demo", "--for", "1h"]);
    assert_eq!(longer["planned"], false);
    lab.clock.pass(SignedDuration::from_mins(130));
    thread::sleep(Duration::from_millis(500));
    assert_eq!(
        lab.google.sessions(),
        [session],
        "it outlives its first end"
    );
    its.result(&["down", "demo", "--yes"]);
    assert_eq!(lab.google.sessions(), [] as [String; 0]);
    assert_eq!(its.result(&["ps"])["open_servers"], 0);
    assert_eq!(lab.google.count("runtimes.create"), 1);
}

#[test]
fn it_ends_by_itself_and_the_next_command_says_so() {
    let lab = Lab::new();
    let id = lab.up()["id"].as_str().expect("an ID").to_owned();
    lab.clock.pass(SignedDuration::from_mins(121));
    wait("its end", || lab.google.sessions().is_empty().then_some(()));
    // This start is allowed, because the first session is gone.
    let next = lab.up();
    let settled = &next["settled"][0];
    assert_eq!(
        (&settled["id"], &settled["outcome"]),
        (&json!(id), &json!("had-ended"))
    );
    lab.computer.result(&["down", "demo", "--yes"]);
}

/// Only a person who has read what Google said lifts the sign, and only at a terminal.
#[test]
fn a_block_is_lifted_by_a_person_who_has_looked() {
    let lab = Lab::new();
    let its = &lab.computer;
    its.refused(&["unblock", "lab"], Cause::Usage);
    let pty = |answer: Option<&str>| {
        let mut pty = lab.at_a_terminal(&["unblock", "lab"]);
        if let Some(answer) = answer {
            pty.wait_for("Type y for yes: ", 0);
            let before = pty.text();
            let said = before
                .find("suspected abusive activity")
                .expect("what Google said");
            let look = before
                .find("https://colab.research.google.com")
                .expect("where to look");
            assert!(said < look, "{before}");
            pty.write(answer);
        }
        let status = pty.ended();
        (status.code(), pty.text())
    };
    let (code, said) = pty(None);
    assert_eq!(code, Some(i32::from(Cause::NotFound.exit_code())), "{said}");

    let message = "Your account was blocked due to suspected abusive activity.";
    let abuse = Fault::Refuse {
        status: 403,
        word: "PERMISSION_DENIED",
        reason: None,
        message,
    };
    lab.google.fail("runtimes.create", abuse);
    let up = [
        "up", "--type", "t4", "--for", "2h", "--name", "demo", "--yes",
    ];
    let refused = |cause: Cause| {
        let (code, mut answer) = its.json(&up);
        assert_eq!(code, i32::from(cause.exit_code()), "{answer}");
        answer["error"].take()
    };
    for _ in 0..2 {
        let why = refused(Cause::NotAllowed);
        assert!(
            why["fix"]
                .as_str()
                .is_some_and(|fix| fix.contains("anyrig unblock")),
            "{why}"
        );
    }
    its.refused(&["unblock", "lab"], Cause::Usage);
    its.refused(&["unblock", "lab", "--yes"], Cause::Usage);
    let (code, _) = pty(Some("n\r"));
    assert_eq!(code, Some(i32::from(Cause::Stopped.exit_code())));
    refused(Cause::NotAllowed);
    assert_eq!(
        lab.google.count("runtimes.create"),
        1,
        "no start while it stands"
    );
    let (code, said) = pty(Some("y\r"));
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(
        lab.google.count("runtimes.create"),
        1,
        "it starts nothing itself"
    );
    lab.up();
    its.result(&["down", "demo", "--yes"]);
}

/// A need goes by what a unit is worth to the person, as the list of types and the start do.
#[test]
fn a_need_goes_by_the_persons_own_rate() {
    let lab = Lab::new();
    let its = &lab.computer;
    let plan = ["up", "--need", "gpu=1,usd=0.03", "--for", "2h", "--dry-run"];
    let why = its.json(&plan).1;
    assert_eq!(why["error"]["cause"], "wrong-region", "{why}");
    let file = its.home().join("config.toml");
    let config = fs::read_to_string(&file).expect("read");
    write_config(its, &(config + "[rates]\ncolab-unit = 0.01\n"));
    let planned = its.result(&plan);
    assert_eq!(planned["server_type"], "t4", "{planned}");
}

/// A session ends when nobody is in contact with it, so nothing that goes on alone can live there.
#[test]
fn a_fleet_a_pool_and_a_model_are_refused_before_anybody_agrees() {
    let lab = Lab::new();
    let fleet = [
        "fleets",
        "start",
        "bench",
        "--type",
        "t4",
        "--count",
        "1",
        "--max-usd",
        "5",
        "--yes",
    ];
    let model = [
        "models", "start", "chat", "--type", "t4", "--port", "8000", "--yes", "--json", "--",
        "./serve",
    ];
    for words in [&fleet[..], &model] {
        let (code, answer) = lab.computer.json_of(words);
        let cause = answer["error"]["cause"].as_str().expect("a cause");
        assert_eq!(cause, Cause::Unsupported.name(), "{answer}");
        assert_eq!(code, i32::from(Cause::Unsupported.exit_code()));
    }
    let path = lab.computer.home().join("config.toml");
    let config = fs::read_to_string(&path).expect("read");
    let config = config + "\n[pools.ci]\ntype = \"t4\"\nday = 5\n";
    fs::write(&path, config).expect("written");
    fs::remove_file(lab.computer.work().join("anyrig.toml")).expect("it was there");
    let mut pty = lab.at_a_terminal(&["pools", "on", "ci", "--yes"]);
    let code = pty.ended().code();
    let said = pty.text();
    assert_eq!(code, Some(Cause::Unsupported.exit_code().into()), "{said}");
    assert_eq!(lab.computer.result(&["ps"])["servers"], json!([]));
}
