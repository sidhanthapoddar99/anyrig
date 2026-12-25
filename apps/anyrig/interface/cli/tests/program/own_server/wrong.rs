//! What stands in the file or on the command line, and could make `ssh` do something else.

use std::path::Path;

use anyrig_fake::Setup;
use anyrig_types::cause::Cause;
use serde_json::json;

use super::Person;
use crate::computer::{CONFIG, text, write_config};

/// Each of them could begin a line, an option, a variable or a command of its own.
fn odd() -> Vec<String> {
    let long = "x".repeat(10_000);
    let all = [
        "a\nProxyCommand touch pwned",
        "a\"b",
        "a'b",
        "%h",
        "${HOME}",
        "$(touch pwned)",
        "`touch pwned`",
        "-oProxyCommand=touch pwned",
        "a b",
        "a\\b",
        "",
        &long,
    ];
    all.map(str::to_owned).into()
}

#[test]
fn an_odd_word_reaches_neither_ssh_nor_the_file() {
    let person = Person::with_a_server();
    let before = person.config();
    let (ssh, taken) = (person.servers.ssh(1), person.servers.taken());
    let key = person.servers.fingerprint(1);
    let port = ssh.rsplit_once(':').expect("a port").1;
    let refused = |words: &[&str]| {
        let words = [&["server", "add"], words, &["--host-key", &key]].concat();
        let output = person.computer.run(&[&words[..], &["--json"]].concat());
        assert!(!output.status.success(), "{words:?}");
        assert_eq!(person.config(), before, "{words:?}");
    };
    for word in odd() {
        refused(&[&word, &ssh]);
        refused(&["other", &format!("{word}@127.0.0.1:{port}")]);
        refused(&["other", &format!("sid@{word}:{port}")]);
        refused(&["other", &format!("sid@127.0.0.1:{word}")]);
        refused(&["other", &ssh, &format!("--via={word}")]);
        refused(&["other", &ssh, &format!("--tunnel={word}")]);
        // Anything else is only a path to `ssh`, and no shell reads it.
        if word.contains(['\n', '"', '\'', '$', '\\']) || word.len() > 1000 {
            refused(&["other", &ssh, &format!("--key=/{word}")]);
        }
        refused(&["other", &ssh, &format!("--folder={word}")]);
    }
    refused(&["other", &ssh, "--folder=~/../up"]);
    refused(&["other", &ssh, "--folder=/a\nb"]);
    refused(&["other", &ssh, "--tunnel=cloudflared"]);
    refused(&["rec_x", &ssh]);
    assert_eq!(person.servers.taken(), taken, "nobody was called");
    assert_no_command_ran(&person);
}

fn assert_no_command_ran(person: &Person) {
    let mut open = vec![person.dir.path().to_owned()];
    while let Some(folder) = open.pop() {
        for one in std::fs::read_dir(folder).expect("read").flatten() {
            assert_ne!(one.file_name(), "pwned", "{}", one.path().display());
            if one.file_type().is_ok_and(|its| its.is_dir()) {
                open.push(one.path());
            }
        }
    }
}

/// The same written into the file by hand, where even a zero byte can stand.
#[test]
fn an_odd_entry_in_the_file_stops_the_work_and_no_rented_server() {
    let person = Person::new();
    let rented = person.up("demo", &[]);
    let taken = person.servers.taken();
    let mut all = odd();
    all.push("a\0b".to_owned());
    for word in all {
        let word = serde_json::to_string(&word).expect("text");
        let ssh = person.servers.ssh(0);
        for line in [
            format!("ssh = {word}"),
            format!("ssh = \"{ssh}\"\nvia = {word}"),
            format!("ssh = \"{ssh}\"\ntunnel = {word}"),
            format!("ssh = \"{ssh}\"\nkey = {word}"),
            format!("ssh = \"{ssh}\"\nfolder = {word}"),
        ] {
            write_config(&person, &format!("{CONFIG}\n[servers.homelab]\n{line}\n"));
            person.refused(&["server", "check"], Cause::Config);
            person.refused(&["server", "confirm", "homelab"], Cause::Config);
        }
        write_config(
            &person,
            &format!("{CONFIG}\n[servers.{word}]\nssh = \"{ssh}\"\n"),
        );
        person.refused(&["server", "check"], Cause::Config);
    }
    assert_eq!(person.servers.taken(), taken, "nobody was called");
    assert_no_command_ran(&person);
    let ran = person.run(&["exec", &rented, "--", "echo", "hi"]);
    assert_eq!(
        text(&ran.stdout),
        "hi\n",
        "an error there keeps nobody away"
    );
}

/// A project file comes with a project, so it may name no way to anywhere.
#[test]
fn a_project_file_that_names_an_own_server_is_refused_whole() {
    let person = Person::with_a_server();
    let good = "name = \"weave\"\nproviders = [\"fake\"]\n";
    for more in [
        "via = \"homelab\"",
        "tunnel = \"cloudflared\"",
        "key = \"~/.ssh/id_ed25519\"",
        "host = \"192.0.2.1\"",
        "host_key = \"SHA256:x\"",
        "ssh = \"sid@192.0.2.1\"",
        "folder = \"~/x\"",
        "[servers.homelab]\nssh = \"sid@192.0.2.1\"",
        "[servers.other]\nvia = \"homelab\"",
    ] {
        person.project(&format!("{good}{more}\n"));
        let words = ["up", "--type", "t3.small", "--name", "demo"];
        person.refused(&words, Cause::Project);
    }
    assert_eq!(person.cloud().starts(), 0);
    person.project("name = \"weave\"\nproviders = [\"own\"]\n");
    person.refused(
        &["up", "--type", "t3.small", "--name", "demo"],
        Cause::Project,
    );
}

/// The person's settings for ssh could send a connection elsewhere or run a program.
#[test]
fn the_settings_of_the_person_are_not_read() {
    let person = Person::new();
    let folder = person.dir.path().join("user/.ssh");
    let mark = person.dir.path().join("pwned");
    super::write(
        &folder.join("config"),
        &format!("Host *\n  ProxyCommand touch {}\n", mark.display()),
    );
    let before = std::fs::read(folder.join("config")).expect("read");
    person.adds("homelab", 0, &[]);
    assert!(
        person
            .run(&["exec", "homelab", "--", "true"])
            .status
            .success()
    );
    assert!(!mark.exists());
    assert_eq!(
        super::names(&folder),
        ["config"],
        "no known host is written there"
    );
    assert_eq!(std::fs::read(folder.join("config")).expect("read"), before);
}

/// Every refusal of a server comes with its own cause, and none of them leaves a run behind.
#[test]
fn a_server_that_is_off_or_strange_is_told_as_that() {
    let person = Person::with_a_server();
    let state = || person.result(&["server", "check"])["servers"][0]["state"].take();
    assert_eq!(state(), "reachable");
    person.servers.shut(0);
    person.no_exec(Cause::NoConnection);
    assert_eq!(state(), "not-reachable");
    person.servers.open_again(0);
    assert_eq!(state(), "reachable");
    let refuses = Setup {
        refuses: true,
        ..Setup::default()
    };
    person.is_like(&refuses);
    person.no_exec(Cause::NoConnection);
    assert_eq!(state(), "login-refused");
    person.is_like(&Setup::default());
    person.cloud().pass_time(jiff::SignedDuration::from_mins(5));
    person.servers.give_host_key(0, "rsa");
    person.servers.cut();
    person.no_exec(Cause::HostKey);
    assert_eq!(state(), "another-host-key");
    let past = person.result(&["history"]);
    assert_eq!(past["runs"], json!([]));
    // What it said about itself while it was fine is still there, with its time.
    let its = person.server("homelab");
    assert!(
        its["specs"]["cpus"].is_u64() && its["asked_at"] != its["checked_at"],
        "{its}"
    );
    assert!(Path::new(&person.home()).join("keys").exists());
}
