//! `anyrig cli`: the provider's own program, which is a script here, on a `PATH` of its own.

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Output};

use anyrig_types::cause::Cause;
use serde_json::Value;

use crate::computer::{Computer, text, write_config};

const CONFIG: &str = r#"
[defaults]
account = "work"

[accounts.work]
provider = "NAME"
profile = "first"
region = "here-1"

[accounts.other]
provider = "NAME"
profile = "second"

[caps]
day = 10
"#;

/// The provider that is tried, its program, and words that start a server there, that start none, and that
/// nobody here knows.
struct Tried {
    provider: &'static str,
    program: &'static str,
    starts: &'static [&'static str],
    looks: &'static [&'static str],
    unknown: &'static [&'static str],
}

const TRIED: Tried = if cfg!(feature = "aws") {
    Tried {
        provider: "aws",
        program: "aws",
        starts: &["ec2", "run-instances", "--instance-type", "t3.small"],
        looks: &[
            "ec2",
            "describe-instances",
            "--filters",
            "Name=a b,Values=*",
        ],
        unknown: &["ec2", "modify-instance-attribute"],
    }
} else {
    Tried {
        provider: "fake",
        program: "fake-cloud",
        starts: &["rent", "t3.small"],
        looks: &["list", "a b", "*"],
        unknown: &["dance"],
    }
};

/// A computer with that provider, and the folder that holds its program and nothing else.
fn computer() -> (Computer, PathBuf) {
    let computer = Computer::new();
    write_config(&computer, &CONFIG.replace("NAME", TRIED.provider));
    let folder = computer.dir.path().join("tools");
    fs::create_dir(&folder).expect("made");
    let said = computer.dir.path().join("said");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >'{0}'\n/usr/bin/env >'{0}-env'\necho its words\nexit 7\n",
        said.display()
    );
    let program = folder.join(TRIED.program);
    // Written by another process, so that no test which starts a program meanwhile holds it open.
    let written = std::process::Command::new("sh")
        .args(["-c", "printf %s \"$1\" >\"$2\"", "sh", &script])
        .arg(&program)
        .status();
    assert!(written.expect("sh starts").success());
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).expect("chmod");
    (computer, folder)
}

fn cli(computer: &Computer, tools: &PathBuf, own: &[&str], words: &[&str]) -> Output {
    let own = [&["cli"], own, &["--"], words].concat();
    let mut command = computer.command(&own);
    command.env("PATH", tools);
    command.env("AWS_ACCESS_KEY_ID", "of-the-app");
    command.env("AWS_PROFILE", "of-the-app");
    command.env("FAKE_CLOUD_KEY", "of-the-app");
    command.output().expect("it starts")
}

/// What the script was given, and nothing when it was not started.
fn said(computer: &Computer) -> Option<Vec<String>> {
    let file = computer.dir.path().join("said");
    let said = fs::read_to_string(&file).ok()?;
    fs::remove_file(&file).expect("deleted");
    Some(said.lines().map(str::to_owned).collect())
}

#[test]
fn it_runs_with_the_chosen_account_and_region_and_ends_with_its_code() {
    let (computer, tools) = computer();
    for (own, has) in [
        (&[][..], vec!["here-1"]),
        (&["--region", "there-2"], vec!["there-2"]),
        (
            &["--account", "other", "--region", "there-2"],
            vec!["there-2"],
        ),
    ] {
        let output = cli(&computer, &tools, own, TRIED.looks);
        assert_eq!(output.status.code(), Some(7), "{output:?}");
        assert_eq!(text(&output.stdout), "its words\n");
        assert_eq!(text(&output.stderr), "");
        let given = said(&computer).expect("it was started");
        let (before, words) = given.split_at(given.len() - TRIED.looks.len());
        assert_eq!(words, TRIED.looks, "exactly as given");
        for one in has {
            assert!(before.iter().any(|word| word == one), "{before:?}");
        }
        if cfg!(feature = "aws") {
            let profile = if own.contains(&"other") {
                "second"
            } else {
                "first"
            };
            assert_eq!(before[..2], ["--profile", profile]);
        }
        let env = fs::read_to_string(computer.dir.path().join("said-env")).expect("read");
        let mine = if cfg!(feature = "aws") {
            "AWS_"
        } else {
            "FAKE_CLOUD_"
        };
        let mut mine = env.lines().filter(|line| line.starts_with(mine));
        assert!(mine.all(|line| !line.contains("of-the-app")), "{env}");
        assert!(env.contains("PATH="), "everything else stays");
    }
}

#[test]
fn a_start_is_refused_and_with_force_it_runs_and_says_that_nothing_will_end_it() {
    let (computer, tools) = computer();
    for (words, says, warns) in [
        (
            TRIED.starts,
            "This starts a server that nothing would end",
            "Nothing will end it",
        ),
        (
            TRIED.unknown,
            "anyrig cannot tell whether this starts a server",
            "nothing will end that server",
        ),
    ] {
        let output = cli(&computer, &tools, &[], words);
        assert_eq!(output.status.code(), Some(125));
        let refusal = text(&output.stderr);
        assert!(refusal.contains(says), "{refusal}");
        assert!(
            refusal.contains("anyrig up") && refusal.contains("--force"),
            "{refusal}"
        );
        assert_eq!(said(&computer), None, "it was not started");

        let output = cli(&computer, &tools, &["--force"], words);
        assert_eq!(output.status.code(), Some(7));
        assert!(text(&output.stderr).contains(warns), "{output:?}");
        let given = said(&computer).expect("it was started");
        assert!(given.ends_with(&words.iter().map(ToString::to_string).collect::<Vec<_>>()));
    }
}

#[test]
fn another_login_a_missing_program_and_json_are_refused() {
    let (computer, tools) = computer();
    let another: &[&str] = if cfg!(feature = "aws") {
        &["ec2", "describe-instances", "--profile", "x"]
    } else {
        &["--in", "x", "list"]
    };
    for own in [&[][..], &["--force"]] {
        let output = cli(&computer, &tools, own, another);
        assert_eq!(output.status.code(), Some(125));
        assert!(text(&output.stderr).contains("--account"), "{output:?}");
    }
    let output = cli(&computer, &tools, &["--json"], TRIED.looks);
    let answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(answer["error"]["cause"], Cause::Usage.name());
    let output = cli(&computer, &tools, &["--account", "nobody"], TRIED.looks);
    assert!(text(&output.stderr).contains("no account called nobody"));
    assert_eq!(said(&computer), None);

    let output = cli(
        &computer,
        &computer.dir.path().join("empty"),
        &[],
        TRIED.looks,
    );
    assert_eq!(
        output.status.code(),
        Some(i32::from(Cause::NoLogin.exit_code()))
    );
    let missing = format!("The program {} is not on this computer", TRIED.program);
    assert!(text(&output.stderr).contains(&missing), "{output:?}");
}
