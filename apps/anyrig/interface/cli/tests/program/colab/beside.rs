//! A session at Google Colab beside a person's own server: each command does with either what that one can do, and
//! both stand in one config.toml.

use std::process::{Child, Stdio};

use anyrig_fake::OwnServers;

use super::*;

const LONG: &str = "echo up; exec sleep 300";

impl Lab {
    fn config(&self) -> String {
        fs::read_to_string(self.computer.home().join("config.toml")).expect("read")
    }

    /// Adds the server behind the first of these doors, as a program does it.
    pub(super) fn adds(&self, name: &str, servers: &OwnServers) {
        let (ssh, login) = (servers.ssh(0), servers.login().display().to_string());
        let key = servers.fingerprint(0);
        let words = [
            "server",
            "add",
            name,
            &ssh,
            "--key",
            &login,
            "--host-key",
            &key,
        ];
        let owned = self.computer.result(&words);
        assert_eq!(owned["servers"][0]["state"], "reachable", "{owned}");
    }

    /// Begins a command there that nobody ends, and gives its run once it is up.
    fn begins(&self, server: &str) -> (Child, String) {
        let words = ["exec", server, "--", "sh", "-c", LONG];
        let mut command = self.computer.command(&words);
        let mut program = command.stdout(Stdio::piped()).spawn().expect("it starts");
        let mut up = [0; 3];
        let out = program.stdout.as_mut().expect("piped");
        std::io::Read::read_exact(out, &mut up).expect("it is up");
        let past = self.computer.result(&["history"]);
        let mut runs = past["runs"].as_array().expect("a list").iter();
        let open = runs.find(|run| run["ended_at"].is_null());
        let id = open.expect("it runs")["id"].as_str().expect("an ID");
        (program, id.to_owned())
    }
}

#[test]
fn both_kinds_do_the_same_work_and_neither_is_taken_for_the_other() {
    let lab = Lab::new();
    let its = &lab.computer;
    let before = lab.config();
    let servers = OwnServers::new(its.dir.path(), 1);
    lab.adds("box", &servers);
    assert!(lab.config().starts_with(&before), "{}", lab.config());
    let id = lab.up()["id"].as_str().expect("an ID").to_owned();

    for name in ["box", "demo"] {
        work_runs_and_is_ended(&lab, name);
    }
    let ps = its.result(&["ps"]);
    assert_eq!(ps["servers"].as_array().map(Vec::len), Some(1), "{ps}");
    assert_eq!(
        (&ps["servers"][0]["id"], &ps["own_runs"]),
        (&json!(id), &json!([]))
    );

    what_one_of_them_cannot_do_is_refused(&lab);

    its.result(&["server", "forget", "box"]);
    assert_eq!(lab.config(), before);
    let output = its.run(&["exec", "demo", "--", "echo", "still"]);
    assert_eq!(text(&output.stdout), "still\n");
    its.result(&["down", "demo", "--yes"]);
}

fn work_runs_and_is_ended(lab: &Lab, name: &str) {
    let its = &lab.computer;
    let output = its.run(&["exec", name, "--", "echo", name]);
    assert_eq!(text(&output.stdout).trim(), name);
    // Another program ends it, by the run and by the server.
    let (first, run) = lab.begins(name);
    assert_eq!(its.result(&["stop", &run])["runs"][0]["id"], run);
    its.refused(&["stop", &run, "--yes"], Cause::NotFound);
    let (second, third) = (lab.begins(name).0, lab.begins(name).0);
    let stopped = its.result(&["stop", "--all-on", name]);
    assert_eq!(stopped["runs"].as_array().map(Vec::len), Some(2));
    for mut program in [first, second, third] {
        let code = wait("its end", || program.try_wait().expect("asked")).code();
        assert!(code.is_some_and(|code| code > 128), "{name}: {code:?}");
    }
    let late = its.run(&["exec", "--limit", "1s", name, "--", "sleep", "300"]);
    let said = text(&late.stderr);
    assert!(said.contains("the server ended it"), "{name}: {said}");
}

fn what_one_of_them_cannot_do_is_refused(lab: &Lab) {
    let its = &lab.computer;
    // What needs ssh, or a folder that stays, has no meaning for a session. It is not even called for that.
    let asked = lab.google.asked().len();
    let port = its.refused(&["forward", "demo", "8080:0"], Cause::Unsupported);
    let fix = port["fix"].as_str().expect("a way out");
    assert!(fix.contains("curl http://127.0.0.1:8080"), "{port}");
    its.refused(&["clean", "demo", "--yes"], Cause::Unsupported);
    its.refused(&["server", "check", "demo"], Cause::NotFound);
    its.refused(&["server", "forget", "demo", "--yes"], Cause::NotFound);
    assert_eq!(lab.google.asked().len(), asked);
    // And an own server has no end that somebody could move.
    its.refused(
        &["extend", "box", "--for", "1h", "--yes"],
        Cause::Unsupported,
    );
    its.refused(&["down", "box", "--yes"], Cause::Unsupported);
    let up = ["up", "--account", "box", "--type", "t4", "--yes"];
    its.refused(&up, Cause::Unsupported);
    assert_eq!(lab.google.sessions().len(), 1);
}

/// Files go to a session and to an own server without the question that stands before a stranger's machine.
#[test]
fn a_first_push_asks_nothing_on_either() {
    let lab = Lab::new();
    let its = &lab.computer;
    let servers = OwnServers::new(its.dir.path(), 1);
    lab.adds("box", &servers);
    lab.up();
    fs::create_dir(its.work().join("app")).expect("made");
    fs::write(its.work().join("app/a"), "one").expect("written");
    for name in ["box", "demo"] {
        assert_eq!(its.result(&["push", name, "app"])["files"], 1);
        let output = its.run(&["exec", name, "--", "cat", "a"]);
        assert_eq!(text(&output.stdout), "one", "{name}");
    }
    its.result(&["down", "demo", "--yes"]);
}

/// Each contact keeps a session awake that would end when nobody uses it. So nobody goes there to see how busy it is,
/// and only the samples of a command say so.
#[test]
fn how_busy_it_is_never_keeps_it_awake() {
    let lab = Lab::new();
    let its = &lab.computer;
    let servers = OwnServers::new(its.dir.path(), 1);
    lab.adds("box", &servers);
    lab.up();
    let session = lab.google.sessions().remove(0);
    let asked = || (lab.google.asked().len(), lab.google.kernels(&session));
    let before = asked();
    let refused = its.refused(&["usage", "demo", "--look"], Cause::Unsupported);
    let fix = refused["fix"].as_str().expect("a way");
    assert!(fix.contains("exec --sample"), "{refused}");
    let all = its.result(&["usage", "--look"]);
    assert_eq!(asked(), before, "{all}");
    let of = |all: &Value, name: &str| {
        let mut servers = all["servers"].as_array().expect("a list").iter();
        servers.find(|one| one["name"] == name).expect(name).clone()
    };
    assert!(of(&all, "box")["looked_at"].is_string(), "{all}");
    let demo = of(&all, "demo");
    assert_eq!(
        (&demo["looked_at"], &demo["may_be_looked_at"]),
        (&Value::Null, &json!(false))
    );
    assert_eq!(demo["stands"]["is"], "not-known");
    assert!(its.run(&["usage"]).status.success() && its.run(&["ps", "--use"]).status.success());
    assert_eq!(asked(), before);

    // A command that is sampled says something on its way, over the connection that it has anyhow.
    let output = its.run(&["exec", "--sample", "demo", "--", "sleep", "2.3"]);
    assert!(output.status.success(), "{output:?}");
    let after = asked();
    let demo = of(&its.result(&["usage"]), "demo");
    assert!(demo["looked_at"].is_string(), "{demo}");
    assert_eq!(asked(), after);
    its.result(&["down", "demo", "--yes"]);
}
