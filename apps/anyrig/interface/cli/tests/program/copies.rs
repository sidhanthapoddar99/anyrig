//! `anyrig push` and `anyrig pull` as a script and a person use them, and an anyrig that is killed in the
//! middle of either.

use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyrig_types::cause::Cause;
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

use crate::{
    computer::{Computer, Paused, text, wait},
    pty::Pty,
    work::answer,
};

/// A server, and the project `app` with a few files here.
struct Project {
    computer: Computer,
    server: String,
}

impl Project {
    fn new() -> Self {
        let computer = Computer::ready();
        computer.project("name = \"loom\"\nproviders = [\"fake\"]\n");
        let server = computer.up("demo", &["--yes", "--project", "loom"]);
        let project = Self { computer, server };
        project.write(&[
            ("a", "one"),
            ("b/c", "one"),
            (".env", "secret"),
            ("b/.env.local", "secret"),
        ]);
        project
    }

    fn here(&self, path: &str) -> PathBuf {
        self.computer.dir.path().join("user").join(path)
    }

    /// A path in the home of the server's user.
    fn there(&self, path: &str) -> PathBuf {
        self.computer
            .doors
            .as_ref()
            .expect("doors")
            .home()
            .join(path)
    }

    fn write(&self, files: &[(&str, &str)]) {
        for (path, text) in files {
            let path = self.here("app").join(path);
            fs::create_dir_all(path.parent().expect("a folder")).expect("made");
            fs::write(path, text).expect("written");
        }
    }

    fn app(&self) -> String {
        // As anyrig names it: on a Mac the folder of the test stands behind a link.
        let app = self.here("app");
        let app = app.canonicalize().unwrap_or(app);
        app.to_str().expect("text").to_owned()
    }

    fn push(&self) -> Value {
        self.computer.result(&["push", "demo", &self.app()])
    }

    fn copies(&self) -> Vec<Value> {
        let past = self.computer.result(&["history"]);
        past["copies"].as_array().expect("a list").clone()
    }

    /// What a command there prints about one file, and the exit code of `anyrig exec`.
    fn cat(&self, file: &str) -> (Option<i32>, String) {
        let output = self.computer.run(&["exec", "demo", "--", "cat", file]);
        (output.status.code(), text(&output.stdout).to_owned())
    }
}

fn code(cause: Cause) -> Option<i32> {
    Some(cause.exit_code().into())
}

fn names(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<_> = all
        .map(|one| one.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// What a push of the project never sends.
fn secrets() -> Value {
    json!([
        {"path": ".env", "why": "secrets"},
        {"path": "b/.env.local", "why": "secrets"},
    ])
}

#[test]
fn a_look_lists_every_file_and_copies_none() {
    let project = Project::new();
    let app = project.app();
    let look = project
        .computer
        .result(&["push", "demo", &app, "--dry-run"]);
    assert_eq!(look["would_copy"], json!(["a", "b/c"]));
    assert_eq!(
        (&look["left_out"], &look["is_dry_run"]),
        (&secrets(), &json!(true))
    );
    assert_eq!(look["id"], Value::Null);
    assert!(!project.there("work").exists());
    assert_eq!(project.copies(), Vec::<Value>::new());
    let sent = project.push();
    assert_eq!((&look["to"], &look["bytes"]), (&sent["to"], &sent["bytes"]));
}

/// A hook of git runs with variables that send every other git to the hook's repository.
#[test]
fn a_push_out_of_a_git_hook_asks_the_right_repository() {
    let project = Project::new();
    project.write(&[(".gitignore", "out"), ("out", "ignored")]);
    let other = project.here("other");
    fs::create_dir(&other).expect("made");
    for folder in [project.here("app"), other.clone()] {
        let mut git = Command::new("git");
        git.env("HOME", project.here(""))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        let made = git.args(["init", "-q"]).arg(&folder).status();
        assert!(made.expect("git starts").success());
    }
    let output = project
        .computer
        .command(&["push", "demo", &project.app(), "--dry-run", "--json"])
        .env("GIT_DIR", other.join(".git"))
        .env("GIT_WORK_TREE", &other)
        .output();
    let (code, look) = answer(&output.expect("it starts"));
    assert_eq!(code, Some(0), "{look}");
    assert_eq!(
        look["result"]["would_copy"],
        json!([".gitignore", "a", "b/c"])
    );
}

#[test]
fn a_push_a_command_and_a_pull_work_together() {
    let project = Project::new();
    let sent = project.push();
    let to = project.there("work/app");
    let expected = json!({
        "id": sent["id"], "started_at": sent["started_at"], "ended_at": sent["ended_at"],
        "is_dry_run": false, "server": project.server, "server_name": "demo", "from": project.app(),
        "to": to, "files": 2, "bytes": 6, "removed": 0, "left_out": secrets(), "would_copy": null,
        "server_ends_at": "2026-01-01T04:00:00Z",
    });
    assert_eq!(sent, expected);
    assert_eq!(names(&to), ["a", "b"]);

    let script = "mkdir out && cat a b/c >out/all";
    let words = ["--json", "exec", "demo", "--", "sh", "-c", script];
    let (code, ran) = answer(&project.computer.run(&words));
    assert_eq!((code, &ran["result"]["folder"]), (Some(0), &json!(to)));
    let back = project.here("back");
    let back = back.to_str().expect("text");
    let pulled = project.computer.result(&["pull", "demo", "out", back]);
    assert_eq!((&pulled["to"], &pulled["files"]), (&json!(back), &json!(1)));
    assert_eq!(
        fs::read_to_string(project.here("back/all")).expect("read"),
        "oneone"
    );
    project
        .computer
        .refused(&["pull", "demo", "out", back], Cause::InTheWay);
    assert_the_history_has_both(&project, &sent["id"]);
}

fn assert_the_history_has_both(project: &Project, sent: &Value) {
    let copies = project.copies();
    let [pull, push] = &copies[..] else {
        panic!("two copies: {copies:?}");
    };
    for (copy, direction, files) in [(pull, "pull", 1), (push, "push", 2)] {
        assert_eq!(copy["direction"], direction);
        assert_eq!(
            (&copy["files"], &copy["outcome"]),
            (&json!(files), &json!("whole"))
        );
        assert_eq!(
            (&copy["project"], &copy["server"]),
            (&json!("loom"), &json!(project.server))
        );
        assert_ne!(copy["ended_at"], Value::Null);
    }
    assert_eq!(push["id"], *sent);
    let listed = project.computer.run(&["history"]);
    let listed = text(&listed.stdout);
    assert!(
        listed.contains("from demo") && listed.contains("whole"),
        "{listed}"
    );
}

#[test]
fn a_person_reads_what_went_and_what_stayed() {
    let project = Project::new();
    let run = |folder: &str, words: &[&str]| {
        let mut command = project.computer.command(words);
        let output = command.current_dir(project.here(folder)).output();
        let output = output.expect("it starts");
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout).to_owned()
    };
    let said = run("app", &["push", "demo", ".", "--dry-run"]);
    assert!(said.contains("2 files with 6 B would go to "), "{said}");
    assert!(said.contains("Nothing was copied"), "{said}");
    let said = run("app", &["push", "demo", "."]);
    assert!(said.contains("/work/app on demo"), "{said}");
    for left in ["Left out: .env, ", "Left out: b/.env.local, "] {
        assert!(said.contains(left), "{said}");
    }
    fs::remove_file(project.here("app/a")).expect("removed");
    assert!(run("app", &["push", "demo", "."]).contains("gone here: 1 file"));
    symlink("/etc/passwd", project.there("work/app/b/away")).expect("a link");
    let said = run("", &["pull", "demo", "b"]);
    assert!(
        said.contains("Left out: away, a link that leads out"),
        "{said}"
    );
    assert_eq!(names(&project.here("b")), ["c"]);
}

/// The name of the folder here is taken from what was asked for, and a pull never writes over it.
#[test]
fn a_mistake_is_refused_before_anything_is_copied() {
    let project = Project::new();
    let (app, computer) = (project.app(), &project.computer);
    let secret = format!("{app}/.env");
    let nothing = format!("{app}/nothing");
    computer.refused(&["push", "demo", &secret], Cause::Usage);
    computer.refused(&["push", "demo", &nothing], Cause::Usage);
    computer.refused(&["push", "nobody", &app], Cause::NotFound);
    computer.refused(&["pull", "demo", "~"], Cause::Usage);
    computer.refused(&["pull", "demo", "~/nothing", &nothing], Cause::NoFolder);
    fs::create_dir_all(project.there("work/app")).expect("made");
    fs::write(project.there("work/app/theirs"), "x").expect("written");
    computer.refused(&["push", "demo", &app], Cause::InTheWay);
    computer.refused(&["push", "demo", &app, "--dry-run"], Cause::InTheWay);
    assert_eq!(project.copies(), Vec::<Value>::new());
    computer.result(&["push", "demo", &app, "--overwrite"]);
    assert_eq!(names(&project.there("work/app")), ["a", "b", "theirs"]);
}

/// The next command never runs with files of a copy that is not whole, and says what to do.
#[test]
pub(crate) fn a_push_whose_anyrig_was_killed_is_whole_or_refused() {
    for (step, is_whole) in [
        ("push.recorded", false),
        ("push.sending", false),
        ("push.sent", true),
        ("push.answered", true),
    ] {
        for has_a_copy in [false, true] {
            kill_a_push(step, is_whole, has_a_copy);
        }
    }
}

fn kill_a_push(step: &str, is_whole: bool, has_a_copy: bool) {
    let project = Project::new();
    if has_a_copy {
        project.push();
        project.write(&[("a", "two")]);
    }
    let paused: Paused = project
        .computer
        .until(step, &["push", "demo", &project.app()]);
    let open = project.copies().remove(0);
    assert_eq!(open["outcome"], Value::Null, "{step}");
    let folder = project.there("work/.app.anyrig");
    if step == "push.sending" {
        wait("its work on the server", || {
            let its = names(&folder);
            its.iter()
                .any(|name| name.starts_with("new-"))
                .then_some(())
        });
    }
    if step == "push.sent" {
        // All of it is on its way to the server, and nobody will be there to read the answer.
        let list = project.there("work/.app.anyrig/last");
        let id = open["id"].as_str().expect("an ID").to_owned();
        wait("the list", || {
            let list = fs::read(&list).ok()?;
            String::from_utf8_lossy(&list).contains(&id).then_some(())
        });
    }
    drop(paused);
    // The server puts away what the killed one left, and the next push would be refused while it does.
    wait("the end of its work", || {
        let is_over = !folder.exists() || names(&folder) == ["last", "node"];
        is_over.then_some(())
    });
    let what = format!("{step}, with a copy: {has_a_copy}");
    let new = if has_a_copy { "two" } else { "one" };
    let (expected, outcome) = if is_whole {
        ((Some(0), new.to_owned()), "whole")
    } else {
        ((code(Cause::CopyBroken), String::new()), "broken-off")
    };
    assert_eq!(project.cat("a"), expected, "{what}");
    if !is_whole {
        let there = fs::read_to_string(project.there("work/app/a")).ok();
        assert_eq!(there.as_deref(), has_a_copy.then_some("one"), "{what}");
    }
    let closed = project.copies().remove(0);
    assert_eq!(
        (&closed["id"], &closed["outcome"]),
        (&open["id"], &json!(outcome)),
        "{what}"
    );
    project.push();
    assert_eq!(project.cat("a").1, new, "{what}");
    assert_eq!(
        names(&project.there("work")),
        [".app.anyrig", "app"],
        "{what}"
    );
    assert_eq!(
        names(&project.there("work/.app.anyrig")),
        ["last", "node"],
        "{what}"
    );
}

#[test]
pub(crate) fn a_pull_whose_anyrig_was_killed_leaves_nothing_behind() {
    for (step, is_there) in [
        ("pull.recorded", false),
        ("pull.unpacked", false),
        ("pull.placed", true),
    ] {
        let project = Project::new();
        project.push();
        let back = project.here("back");
        let words = ["pull", "demo", ".", back.to_str().expect("text")];
        drop(project.computer.until(step, &words));
        assert_eq!(back.exists(), is_there, "{step}");
        // The next copy or command cleans up.
        assert_eq!(project.cat("a").0, Some(0), "{step}");
        let expected: &[&str] = if is_there { &["app", "back"] } else { &["app"] };
        assert_eq!(names(&project.here("")), expected, "{step}");
        let copy = project.copies().remove(0);
        assert_eq!(
            (&copy["direction"], &copy["outcome"]),
            (&json!("pull"), &json!("not-known"))
        );
        if is_there {
            assert_eq!(names(&back), ["a", "b"]);
        }
    }
}

#[test]
fn ctrl_c_breaks_a_copy_off() {
    let project = Project::new();
    project.push();
    project.write(&[("a", "two")]);
    let app = project.app();
    let out = project.here("back");
    let out = out.to_str().expect("text");
    let words: [(&str, &[&str]); 3] = [
        ("push.recorded", &["push", "demo", &app]),
        ("push.sending", &["push", "demo", &app]),
        ("pull.unpacked", &["pull", "demo", ".", out]),
    ];
    for (step, words) in words {
        let paused = project.computer.until(step, words);
        let process = Pid::from_child(&paused.process);
        kill_process(process, Signal::INT).expect("told");
        std::thread::sleep(std::time::Duration::from_millis(100));
        let output = paused.finish();
        let said = text(&output.stderr);
        assert_eq!(output.status.code(), code(Cause::Stopped), "{step}: {said}");
        assert_eq!(project.copies()[0]["outcome"], "broken-off", "{step}");
        assert_eq!(names(&project.here("")), ["app"], "{step}");
        assert_eq!(
            names(&project.there("work/.app.anyrig")),
            ["last", "node"],
            "{step}"
        );
        assert_eq!(
            fs::read_to_string(project.there("work/app/a")).expect("read"),
            "one"
        );
    }
}

/// The end of a server closes what was still open there.
#[test]
fn a_copy_ends_with_its_server() {
    let project = Project::new();
    let app = project.app();
    drop(
        project
            .computer
            .until("push.sending", &["push", "demo", &app]),
    );
    project.computer.result(&["down", "demo"]);
    let copy = project.copies().remove(0);
    assert_ne!(copy["ended_at"], Value::Null);
    assert_eq!(copy["outcome"], "not-known");
}

#[test]
fn only_a_person_gets_a_line_of_progress() {
    let project = Project::new();
    fs::write(project.here("app/big"), vec![7; 3_000_000]).expect("written");
    // Slow enough to be seen: the server takes a moment before it reads on.
    let programs = project.computer.doors.as_ref().expect("doors").programs();
    let tar = programs.join("tar");
    fs::write(&tar, "#!/bin/sh\nsleep 2\nexec /usr/bin/tar \"$@\"\n").expect("written");
    fs::set_permissions(&tar, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("set");
    let app = project.app();
    let words = ["push", "demo", &app];
    let mut pty = Pty::start(&project.computer.command(&words), (120, 40), true);
    pty.wait_for("of 3.0 MB copied", 0);
    assert!(pty.ended().success());
    let said = pty.text();
    assert!(said.contains("Commands run there from now on"), "{said}");
    let output = project
        .computer
        .command(&words)
        .stderr(Stdio::piped())
        .output();
    assert_eq!(text(&output.expect("it starts").stderr), "");
}
