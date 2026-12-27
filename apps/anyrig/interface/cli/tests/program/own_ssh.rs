//! Which `ssh` settings anyrig goes by: its own for each server, and never the person's.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};

use anyrig_types::cause::Cause;
use serde_json::json;

use crate::{
    computer::{Computer, text},
    work::answer,
};

/// No server is paid for that nobody could get into.
#[test]
fn without_ssh_nothing_starts() {
    let computer = Computer::ready();
    let empty = computer.dir.path().join("empty");
    fs::create_dir(&empty).expect("made");
    let mut command = computer.command(&["up", "--type", "t3.small", "--yes", "--json"]);
    let output = command.env("PATH", &empty).output().expect("it starts");
    let (code, answer) = answer(&output);
    assert_eq!(code, Some(Cause::NoSsh.exit_code().into()));
    assert!(
        answer["error"]["message"]
            .as_str()
            .expect("text")
            .contains("ssh")
    );
    assert_eq!(computer.cloud().starts(), 0);
    let past = computer.result(&["history"]);
    assert_eq!(past["servers"], json!([]));
}

/// Every call of `ssh` names anyrig's own config, and that config names nothing of the person's.
#[test]
fn ssh_goes_by_the_servers_own_config_alone() {
    let computer = Computer::ready();
    let folder = computer.dir.path().join("wrapped");
    let said = folder.join("said");
    fs::create_dir(&folder).expect("made");
    let real = Command::new("sh").args(["-c", "command -v ssh"]).output();
    let real = String::from_utf8(real.expect("found").stdout).expect("a path");
    let script = format!(
        "#!/bin/sh\nprintf '%s ' \"$PWD\" \"$@\" | tr '\\n' ' ' >>'{0}'\necho >>'{0}'\nexec {1} \"$@\"\n",
        said.display(),
        real.trim()
    );
    let ssh = folder.join("ssh");
    fs::write(&ssh, script).expect("written");
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).expect("chmod");
    let path = std::env::var("PATH").expect("a path");
    let path = format!("{}:{path}", folder.display());
    let long = "it's ".repeat(4000);
    for (words, says) in [
        (
            &["up", "--type", "t3.small", "--name", "demo", "--yes"][..],
            "",
        ),
        (&["exec", "demo", "--", "printf", "%s", &long], &long),
    ] {
        let output = computer.command(words).env("PATH", &path).output();
        let output = output.expect("it starts");
        assert!(output.status.success(), "{}", text(&output.stderr));
        assert!(says.is_empty() || text(&output.stdout) == says);
    }
    let id = computer.result(&["ps"])["servers"][0]["id"].take();
    let keys = computer
        .home()
        .join("keys")
        .join(id.as_str().expect("an ID"));
    let calls = fs::read_to_string(&said).expect("it was called");
    assert!(calls.lines().count() >= 3, "{calls}");
    // The shell names the folder as it was entered, or by its whole path on a Mac.
    let begin = format!("{} -F ssh-config ", keys.display());
    let whole = keys.canonicalize().expect("a folder");
    let whole = format!("{} -F ssh-config ", whole.display());
    for call in calls.lines() {
        let is_ours = call.starts_with(&begin) || call.starts_with(&whole);
        assert!(is_ours, "{call}");
        // The socket of an open connection holds 8 KiB on a Mac, and `ssh` fails with a longer command.
        assert!(call.len() < 6000, "{} bytes: {call}", call.len());
    }

    let mut ask = Command::new("ssh");
    ask.args(["-F", "ssh-config", "-G", "server"]);
    let all = ask.current_dir(&keys).output().expect("ssh starts").stdout;
    let all = text(&all);
    for line in [
        "userknownhostsfile known-hosts",
        "globalknownhostsfile /dev/null",
        "identityfile key",
        "identitiesonly yes",
        "identityagent none",
        "stricthostkeychecking true",
        "updatehostkeys false",
        "batchmode yes",
        "forwardagent no",
        "forwardx11 no",
        "clearallforwardings yes",
        "controlpath socket",
    ] {
        assert!(all.lines().any(|its| its == line), "{line}\n{all}");
    }
    assert!(
        !all.contains("proxycommand") && !all.contains(".ssh"),
        "{all}"
    );
}

/// The person's own `~/.ssh` sends every connection elsewhere, and none of its files can be read without
/// hanging for ever. `ssh` finds that folder through the user database, so only a file system of the
/// program's own can put another one there.
#[test]
fn the_persons_own_ssh_folder_is_neither_read_nor_written() {
    const BOX: &str = "/usr/bin/bwrap";
    if !Path::new(BOX).exists() {
        println!("not looked at: {BOX} is not on this computer");
        return;
    }
    let computer = Computer::ready();
    let hostile = computer.dir.path().join("hostile");
    fs::create_dir(&hostile).expect("made");
    fs::set_permissions(&hostile, fs::Permissions::from_mode(0o700)).expect("chmod");
    let fallen = computer.dir.path().join("fallen-for-it");
    fs::write(
        hostile.join("config"),
        format!(
            "Host *\n  ProxyCommand touch {}; false\n  StrictHostKeyChecking no\n",
            fallen.display()
        ),
    )
    .expect("written");
    let state = || {
        let all = fs::read_dir(&hostile).expect("read");
        let mut all: Vec<_> = all
            .map(|one| {
                let one = one.expect("read");
                let its = one.metadata().expect("read");
                (one.file_name(), its.len(), its.modified().expect("a time"))
            })
            .collect();
        all.sort();
        all
    };
    let user = Command::new("sh")
        .args(["-c", "eval echo ~$(id -un)"])
        .output();
    let user = String::from_utf8(user.expect("it starts").stdout).expect("a path");
    let own = Path::new(user.trim()).join(".ssh");
    if !own.is_dir() {
        println!(
            "not looked at: {} is not there to be covered",
            own.display()
        );
        return;
    }
    let empty = computer.dir.path().join("empty-config");
    fs::write(&empty, "").expect("written");
    let boxed = |program: &Path, words: &[&str]| {
        let mut command = computer.command(&[]);
        let envs: Vec<_> = command
            .get_envs()
            .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
            .collect();
        command = Command::new(BOX);
        command.args(["--dev-bind", "/", "/", "--bind"]);
        command.arg(&hostile).arg(&own);
        // The system's own settings belong to nobody in there, and ssh refuses them for that.
        if Path::new("/etc/ssh/ssh_config").exists() {
            command
                .arg("--ro-bind")
                .arg(&empty)
                .arg("/etc/ssh/ssh_config");
        }
        command.arg(program).args(words).envs(envs);
        command.current_dir(computer.work());
        command.stdin(Stdio::null()).output().expect("it starts")
    };
    // The trap works for whoever goes by that folder.
    let fell = boxed(Path::new("ssh"), &["127.0.0.1", "true"]);
    assert!(!fell.status.success());
    assert!(fallen.exists(), "{}", text(&fell.stderr));
    fs::remove_file(&fallen).expect("removed");
    // From now on, whoever opens one of its files waits for ever.
    fs::remove_file(hostile.join("config")).expect("removed");
    for name in [
        "config",
        "known_hosts",
        "known_hosts2",
        "id_ed25519",
        "id_rsa",
        "id_ecdsa",
    ] {
        let made = Command::new("mkfifo").arg(hostile.join(name)).status();
        assert!(made.expect("mkfifo starts").success());
    }
    let before = state();

    let up = ["up", "--type", "t3.small", "--name", "demo", "--yes"];
    let output = boxed(&computer.program, &up);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let output = boxed(&computer.program, &["exec", "demo", "--", "echo", "hello"]);
    assert_eq!(text(&output.stdout), "hello\n", "{}", text(&output.stderr));
    assert!(!fallen.exists());
    assert_eq!(state(), before);
}
