//! What a person is asked, and what is never asked.

use anyrig_fake::Setup;
use anyrig_types::cause::Cause;

use super::Person;
use crate::pty::Pty;

const SIZE: (u16, u16) = (160, 50);

impl Person {
    fn types(&self, words: &[&str]) -> Pty {
        Pty::start(&self.command(words), SIZE, true)
    }
}

#[test]
fn a_host_key_is_shown_and_only_y_takes_it() {
    let person = Person::new();
    let before = person.config();
    let (ssh, login) = (person.servers.ssh(0), person.servers.login());
    let words = [
        "server",
        "add",
        "homelab",
        &ssh,
        "--key",
        login.to_str().expect("text"),
    ];
    for (answer, takes) in [("n\r", false), ("\r", false), ("y\r", true)] {
        let mut pty = person.types(&words);
        let from = pty.wait_for("Type y for yes: ", 0);
        let shown = pty.text();
        assert!(shown.contains(&person.servers.fingerprint(0)), "{shown}");
        assert!(
            shown.contains("ssh-keygen -l -f /etc/ssh/ssh_host_ed25519_key.pub"),
            "{shown}"
        );
        assert!(
            !person.servers.log(0).contains("Accepted"),
            "nobody has logged in"
        );
        pty.write(answer);
        let status = pty.ended();
        pty.wait_for(
            if takes {
                "Logging in once"
            } else {
                "nothing was written"
            },
            from,
        );
        assert_eq!(
            (status.success(), person.config() != before),
            (takes, takes)
        );
        let known = person.result(&["server", "list"])["servers"]
            .as_array()
            .map(Vec::len);
        assert_eq!(known, Some(usize::from(takes)));
        let folders = std::fs::read_dir(person.home().join("keys")).map_or(0, Iterator::count);
        assert_eq!(folders, usize::from(takes), "nothing of a first look stays");
    }

    // Another key later needs more than a quick y.
    person.servers.give_host_key(0, "ed25519");
    person.servers.cut();
    person.no_exec(Cause::HostKey);
    let confirm = ["server", "confirm", "homelab"];
    for (answer, takes) in [("y\r", false), ("homelab\r", true)] {
        let mut pty = person.types(&confirm);
        pty.wait_for("type the whole name homelab: ", 0);
        assert!(pty.text().contains("ANOTHER host key"), "{}", pty.text());
        pty.write(answer);
        assert_eq!(pty.ended().success(), takes, "{answer:?}");
    }
    assert!(
        person
            .run(&["exec", "homelab", "--", "true"])
            .status
            .success()
    );
}

/// `ssh` would ask in the terminal itself, past everything that anyrig prints.
#[test]
fn no_password_is_asked_for() {
    let person = Person::with_a_server();
    let setup = Setup {
        lines: "PasswordAuthentication yes\nKbdInteractiveAuthentication yes\n".to_owned(),
        refuses: true,
        ..Setup::default()
    };
    person.is_like(&setup);
    for words in [
        &["exec", "homelab", "--", "true"][..],
        &["ssh", "homelab"],
        &["server", "check"],
    ] {
        let mut pty = person.types(words);
        let status = pty.ended();
        pty.wait_for("refused the login", 0);
        let text = pty.text();
        assert!(
            !text.to_lowercase().contains("password"),
            "{words:?}: {text}"
        );
        assert_eq!(status.success(), words[0] == "server", "{words:?}: {text}");
    }
}
