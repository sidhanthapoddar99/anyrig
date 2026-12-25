//! What a person's own server says is hostile until it is checked: it may be broken, full or taken over.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use anyrig_access::{Entry, LIMITS, Limits, Own, first_look, not_confirmed};
use anyrig_fake::Setup;
use anyrig_types::{cause::Cause, id::RecordId, own::Reach, record::Record};

use crate::{
    copies::{Copies, assert_cause, names, write},
    rig::{PATIENT, Rig, SOON},
    server::way_to,
};

/// What `sshd` says for each login that it took.
fn logins(rig: &Rig, at: usize) -> usize {
    rig.doors.log(at).matches("Accepted publickey").count()
}

#[tokio::test]
async fn another_host_key_gets_no_login_and_nothing_else() {
    let copies = Copies::new().await;
    let rig = &copies.rig;
    copies.write(&[("a", "one")]);
    rig.run(&["true"]).await;
    let before = logins(rig, 0);
    for kind in ["ed25519", "ecdsa", "rsa"] {
        rig.doors.give_host_key(0, kind);
        rig.doors.cut();
        assert_eq!(
            rig.try_run(&["true"]).await.expect_err("refused").cause,
            Cause::HostKey
        );
        assert_cause(copies.push().await, Cause::HostKey);
        assert_cause(copies.pull("a", "back").await, Cause::HostKey);
        let checkup = rig.host().check().await.expect("an answer too");
        assert_eq!(checkup.asked.reach, Reach::AnotherHostKey);
        assert!(checkup.checked.is_none());
        let why = checkup.problem.expect("why").message;
        assert!(
            why.contains(&rig.more.way.known.as_ref().expect("one").fingerprint),
            "{why}"
        );
    }
    assert_eq!(logins(rig, 0), before, "{}", rig.doors.log(0));
    assert_eq!(rig.runs().len(), 1, "nothing ran");
}

/// `ssh` has to be told which kind of key to ask for, and each kind has its own names.
#[tokio::test]
async fn every_kind_of_host_key_is_learned_and_then_taken() {
    let mut rig = Rig::new().await;
    for kind in ["ed25519", "ecdsa", "rsa"] {
        rig.doors.give_host_key(0, kind);
        let own = Own {
            known: None,
            ..rig.more.way.clone()
        };
        let before = logins(&rig, 0);
        let seen = first_look(&rig.home, &own, PATIENT).await.expect("seen");
        assert_eq!(seen.key, rig.doors.host_key(0));
        assert_eq!(seen.fingerprint, rig.doors.fingerprint(0));
        assert_eq!(logins(&rig, 0), before, "a first look offers no key");
        assert!(!rig.doors.log(0).contains(&format!("{kind} login")));
        rig.more.way.known = Some(seen);
        assert_eq!(rig.run(&["echo", kind]).await.1, format!("{kind}\n"));
    }
}

#[tokio::test]
async fn nothing_goes_to_a_server_that_nobody_has_confirmed() {
    let mut copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.rig.more.way.known = None;
    let cause = not_confirmed("demo").cause;
    assert_eq!(
        copies.rig.try_run(&["true"]).await.expect_err("no").cause,
        cause
    );
    assert_cause(copies.push().await, cause);
    assert_cause(copies.pull("a", "back").await, cause);
    let host = copies.rig.host();
    assert_eq!(host.check().await.expect_err("no").cause, cause);
    assert_eq!(host.folders(&[]).await.expect_err("no").cause, cause);
    assert_eq!(copies.rig.doors.taken(), 0, "nobody was even called");
}

#[tokio::test]
async fn one_that_shuts_or_says_nothing_is_given_up_in_time() {
    let rig = Rig::new().await;
    rig.doors.shut(0);
    let own = &rig.more.way;
    let look = || first_look(&rig.home, own, PATIENT);
    let refusal = rig.try_run(&["true"]).await.expect_err("shut");
    assert_eq!(refusal.cause, Cause::NoConnection);
    let words = ["reset", "closed", "Broken pipe"];
    assert!(
        words.iter().any(|word| refusal.message.contains(word)),
        "{refusal:?}"
    );
    assert_eq!(look().await.expect_err("shut").cause, Cause::NoConnection);
    let checkup = rig.host().check().await.expect("an answer too");
    assert_eq!(checkup.asked.reach, Reach::NotReachable);

    rig.doors.open_again(0);
    rig.doors.silence(0);
    let short = Limits {
        connect: SOON,
        ..PATIENT
    };
    let from = Instant::now();
    let seen = first_look(&rig.home, own, short).await;
    assert_eq!(seen.expect_err("silent").cause, Cause::NoConnection);
    // By the limits that were given and not by the usual ones.
    let took = from.elapsed();
    assert!(took < LIMITS.connect, "{took:?}");
}

/// It would take a password, and nobody is asked for one.
#[tokio::test]
async fn one_that_wants_a_password_is_refused() {
    let rig = Rig::new().await;
    let setup = Setup {
        lines: "PasswordAuthentication yes\nKbdInteractiveAuthentication yes\n".to_owned(),
        refuses: true,
        ..Setup::default()
    };
    rig.doors.set_up(0, &setup);
    let refusal = rig.try_run(&["true"]).await.expect_err("refused");
    assert_eq!(refusal.cause, Cause::NoConnection);
    assert!(refusal.message.contains("refused the login"), "{refusal:?}");
    assert!(refusal.fix.contains("ssh-copy-id"), "{refusal:?}");
    let log = rig.doors.log(0);
    assert!(
        !log.contains("Failed password") && !log.contains("keyboard-interactive"),
        "{log}"
    );
    let checkup = rig.host().check().await.expect("an answer too");
    assert_eq!(checkup.asked.reach, Reach::LoginRefused);
}

#[tokio::test]
async fn a_banner_and_a_greeting_are_no_part_of_an_answer() {
    let rig = Rig::new().await;
    let banner = rig.home.root().join("banner");
    write(&banner, "cpus=1\n\0 code 0\0 WELCOME\n");
    let setup = Setup {
        lines: format!("Banner {}\n", banner.display()),
        shell: Some("/bin/bash".into()),
        ..Setup::default()
    };
    rig.doors.set_up(0, &setup);
    for name in [".bashrc", ".zshenv"] {
        write(
            &rig.doors.home_of(0).join(name),
            "echo cpus=1; echo hello >&2\n",
        );
    }
    let expected = (3, "out\n".to_owned(), "err\n".to_owned());
    let words = ["sh", "-c", "echo out; echo err >&2; exit 3"];
    assert_eq!(rig.run(&words).await, expected);
    let checked = rig.host().check().await.expect("asked").checked;
    let cpus = std::thread::available_parallelism().expect("known").get();
    let its = checked.expect("facts").specs.cpus.map(|cpus| cpus as usize);
    assert_eq!(its, Some(cpus));
}

/// Where a shell is not here, its test is one shell shorter.
#[tokio::test]
async fn every_shell_runs_the_same() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    let ash = copies.here("ash");
    let busybox = Path::new("/usr/bin/busybox");
    if busybox.exists() {
        std::os::unix::fs::symlink(busybox, &ash).expect("a link");
    }
    let mut shells: Vec<PathBuf> = ["dash", "bash", "zsh", "ksh", "fish", "tcsh"]
        .map(|name| Path::new("/usr/bin").join(name))
        .into();
    shells.push(ash);
    let mut tried = 0;
    for shell in shells.into_iter().filter(|shell| shell.exists()) {
        let setup = Setup {
            shell: Some(shell.clone()),
            ..Setup::default()
        };
        copies.rig.doors.set_up(0, &setup);
        copies.rig.doors.cut();
        let words = ["printf", "%s|", "it's $HOME", "a\nb", "!!", "\\", "*"];
        let ran = copies.rig.run(&words).await;
        let expected = "it's $HOME|a\nb|!!|\\|*|".to_owned();
        assert_eq!(ran, (0, expected, String::new()), "{}", shell.display());
        copies.push().await.expect("pushed");
        copies.assert_the_new_one_stands(&shell.display().to_string());
        tried += 1;
    }
    assert!(tried > 1);
}

#[tokio::test]
async fn a_user_without_a_shell_is_told_as_that() {
    let rig = Rig::new().await;
    let setup = Setup {
        shell: Some("/usr/sbin/nologin".into()),
        ..Setup::default()
    };
    rig.doors.set_up(0, &setup);
    let refusal = rig.try_run(&["true"]).await.expect_err("no shell");
    assert_eq!(refusal.cause, Cause::NoConnection, "{refusal:?}");
    assert!(refusal.message.contains("shell"), "{refusal:?}");
    assert_eq!(rig.runs(), []);
    let checkup = rig.host().check().await.expect("an answer too");
    assert_eq!(checkup.asked.reach, Reach::NotReachable);
}

#[tokio::test]
async fn an_answer_without_an_end_and_signs_that_no_screen_may_get() {
    let rig = Rig::new().await;
    let flood = "#!/bin/sh\ncase $1 in -s) head -c 1000000000 /dev/zero | tr '\\0' x;; *) echo x86_64;; esac\n";
    rig.doors.program(0, "uname", flood);
    let checked = rig.host().check().await.expect("asked").checked;
    let checked = checked.expect("it answered");
    assert_eq!((checked.system, checked.specs.cpus), (None, None));
    assert_eq!(checked.tools_missing, None, "nobody knows");

    let evil = "#!/bin/sh\nprintf 'Li\\033[2Jnux\\007 \\302\\233m\\342\\200\\256x\\n'\n";
    rig.doors.program(0, "uname", evil);
    rig.doors.program(
        0,
        "sed",
        "#!/bin/sh\ncase $* in *PRETTY*) exit;; esac\nexec /usr/bin/sed \"$@\"\n",
    );
    let checked = rig.host().check().await.expect("asked").checked;
    let system = checked.expect("it answered").system.expect("a name");
    let odd = |c: char| c.is_control() || c == '\u{202e}';
    assert!(system.contains("Li") && !system.contains(odd), "{system:?}");
}

/// A link could lead the files, and a later clean, to anywhere.
#[tokio::test]
async fn a_work_folder_that_is_a_link_is_refused() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    let home = copies.rig.doors.home_of(0);
    let elsewhere = home.join("elsewhere");
    let node = copies.rig.node.as_str();
    fs::create_dir_all(elsewhere.join(node)).expect("made");
    for (link, to) in [
        (home.join("work"), elsewhere.clone()),
        (home.join("work").join(node), elsewhere.join(node)),
    ] {
        let _ = fs::remove_file(home.join("work"));
        fs::create_dir_all(link.parent().expect("a folder")).expect("made");
        std::os::unix::fs::symlink(to, &link).expect("a link");
        let refusal = assert_cause(copies.push().await, Cause::NoFolder);
        assert!(refusal.message.contains("a link"), "{refusal:?}");
        let ran = copies.rig.try_run(&["touch", "here"]).await;
        assert_eq!(ran.expect_err("refused").cause, Cause::NoFolder);
        let folders = copies.rig.host().folders(&[]).await.expect("asked");
        assert_eq!(folders, []);
        assert_eq!(names(&elsewhere), [node]);
        assert_eq!(names(&elsewhere.join(node)), [""; 0]);
    }
}

/// The server in between is held to its own key, and what goes wrong there is not said of the one behind it.
#[tokio::test]
async fn a_server_in_between_is_as_strict() {
    let mut rig = Rig::new().await;
    let gate = Record {
        id: RecordId::from_parts(7, [7; 10]),
        name: "gate".to_owned(),
        ..rig.record.clone()
    };
    let gate = way_to(&rig.doors, 1, &gate);
    let through = |gate: Own, before: &Entry| Entry {
        way: Own {
            via: Some(Box::new(gate)),
            ..before.way.clone()
        },
        ..before.clone()
    };
    rig.more = through(gate.clone(), &rig.more);
    assert_eq!(rig.run(&["echo", "hi"]).await.1, "hi\n");
    assert_eq!((logins(&rig, 0), logins(&rig, 1)), (1, 1), "both in turn");
    let own = Own {
        known: None,
        ..rig.more.way.clone()
    };
    let seen = first_look(&rig.home, &own, PATIENT).await.expect("seen");
    assert_eq!(seen.key, rig.doors.host_key(0));

    rig.doors.give_host_key(1, "ed25519");
    rig.doors.cut();
    let before = logins(&rig, 0);
    let refusal = rig.try_run(&["true"]).await.expect_err("refused");
    assert_eq!(refusal.cause, Cause::HostKey);
    assert!(
        refusal.message.starts_with("The server in between fails."),
        "{refusal:?}"
    );
    let checkup = rig.host().check().await.expect("an answer too");
    assert_eq!(
        checkup.asked.reach,
        Reach::NotReachable,
        "nobody saw the one behind it"
    );
    let refusal = first_look(&rig.home, &own, PATIENT)
        .await
        .expect_err("refused");
    assert_eq!(refusal.cause, Cause::HostKey);
    assert_eq!(logins(&rig, 0), before);

    // Without a confirmed key nobody goes through it at all.
    let unknown = Own {
        known: None,
        ..gate
    };
    rig.more = through(unknown, &rig.more);
    let taken = rig.doors.taken();
    let refusal = rig.try_run(&["true"]).await.expect_err("refused");
    assert_eq!(
        (refusal.cause, rig.doors.taken()),
        (Cause::NotConfirmed, taken)
    );
}

/// Nobody turns an own server off or becomes root on it, whatever is done there.
#[tokio::test]
async fn nothing_calls_for_root_or_an_end() {
    let copies = Copies::new().await;
    copies.write(&[("a", "one")]);
    copies.push().await.expect("pushed");
    let asked = anyrig_base::stop::Asked::default();
    copies
        .rig
        .run_sampled(&["true"], &asked)
        .await
        .expect("it ran");
    copies.rig.host().check().await.expect("asked");
    let run = copies.rig.lose("echo up; sleep 300", None).await;
    copies.rig.host().stop_run(&run).await.expect("asked");
    assert_eq!(copies.rig.doors.was_called(0), "");
    // It is there to be called.
    let sudo = copies.rig.run(&["sudo", "-n", "true"]).await;
    assert_eq!(
        (sudo.0, copies.rig.doors.was_called(0).as_str()),
        (1, "sudo -n true\n")
    );
}
