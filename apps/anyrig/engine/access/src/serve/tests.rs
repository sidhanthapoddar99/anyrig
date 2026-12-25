use std::{fs, process::Command};

use super::*;

const HEAD: &str = "readable\n  sl  local_address rem_address   st tx_queue rx_queue\n";

#[test]
fn a_port_that_others_can_reach_is_told_from_one_of_the_server_itself() {
    let line = |address: &str, state: &str| {
        format!("{HEAD}   0: {address} 00000000:0000 {state} 00000000:00000000\n")
    };
    let of = |address: &str, state: &str| reach(&line(address, state), 8000);
    assert_eq!(of("0100007F:1F40", "0A"), Some(Reach::Itself));
    assert_eq!(of("00000000:1F40", "0A"), Some(Reach::Others));
    assert_eq!(of("0100007F:1F40", "01"), None);
    assert_eq!(of("00000000:1F41", "0A"), None);
    let six = "00000000000000000000000000000000:1F40";
    assert_eq!(of(six, "0A"), Some(Reach::Others));
    let own = "00000000000000000000000001000000:1F40";
    assert_eq!(of(own, "0A"), Some(Reach::Itself));
    // One closed door does not hide an open one.
    let both = line("0100007F:1F40", "0A") + "   1: 0A00000A:1F40 00000000:0000 0A 0:0\n";
    assert_eq!(reach(&both, 8000), Some(Reach::Others));
}

/// Runs the words of a job as the server does, in a home of its own.
struct There {
    dir: tempfile::TempDir,
    model: RecordId,
}

impl There {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a folder"),
            model: RecordId::from_parts(1, [1; 10]),
        }
    }

    fn secrets(&self, all: &[(&str, &str)]) {
        let its = self
            .dir
            .path()
            .join(".anyrig/serve")
            .join(self.model.as_str());
        fs::create_dir_all(&its).expect("made");
        let env: String = all
            .iter()
            .map(|(name, value)| format!("{name}={value}\n"))
            .collect();
        let hide = all
            .iter()
            .map(|(_, value)| format!("s/{}/[secret]/g\n", as_pattern(value)));
        fs::write(its.join("env"), env).expect("written");
        fs::write(its.join("hide"), hide.collect::<String>()).expect("written");
    }

    fn run(&self, words: &[OsString]) -> (Option<i32>, String) {
        let bin = self.dir.path().join("bin");
        fs::create_dir_all(&bin).expect("made");
        let path = std::env::var("PATH").unwrap_or_default();
        let done = Command::new(&words[0])
            .args(&words[1..])
            .env("HOME", self.dir.path())
            .env("PATH", format!("{}:{path}", bin.display()))
            .output()
            .expect("it runs");
        let text = String::from_utf8_lossy(&done.stdout).into_owned();
        (
            done.status.code(),
            text + &String::from_utf8_lossy(&done.stderr),
        )
    }
}

/// Whoever reads what the model printed, or lists the processes, never sees a secret.
#[test]
fn a_program_gets_its_secret_and_what_it_prints_does_not_hold_it() {
    let there = There::new();
    let value = r"hf_a.b*c/[d]$^\e&'f";
    there.secrets(&[("TOKEN", value), ("OTHER", "one two")]);
    let program = format!(
        "[ \"$TOKEN\" = '{}' ] && [ \"$OTHER\" = 'one two' ] && printf '%s\\n' \"it is $TOKEN.\" && echo \"$OTHER\" >&2; exit 7",
        value.replace('\'', r"'\''")
    );
    let words = ["sh", "-c", &program].map(str::to_owned);
    let words = serves(&there.model, &words);
    let (code, said) = there.run(&words);
    assert_eq!(said, "it is [secret].\n[secret]\n");
    assert_eq!(code, Some(7), "the code is the one of the program");
}

#[test]
fn a_program_without_secrets_runs_as_it_is() {
    let there = There::new();
    let words = serves(
        &there.model,
        &["sh", "-c", "echo hi; exit 3"].map(str::to_owned),
    );
    assert_eq!(there.run(&words), (Some(3), "hi\n".to_owned()));
}

#[test]
fn a_container_opens_its_port_to_the_server_alone_and_shows_no_secret() {
    let there = There::new();
    there.secrets(&[("HF_TOKEN", "hf_very_secret")]);
    let docker = there.dir.path().join("bin/docker");
    fs::create_dir_all(docker.parent().expect("a folder")).expect("made");
    fs::write(&docker, "#!/bin/sh\necho \"$*\"\n").expect("written");
    let made = Command::new("chmod").arg("755").arg(&docker).status();
    assert!(made.expect("it runs").success());
    let image = (
        "some/image:1",
        &["--model".to_owned(), "a/b".to_owned()][..],
    );
    let words = serves_image(&there.model, Docker::AsUser, 8000, image);
    let (_, said) = there.run(&words);
    let file = there
        .dir
        .path()
        .join(".anyrig/serve")
        .join(there.model.as_str());
    assert_eq!(
        said,
        format!(
            "run --rm --name anyrig-{} --env-file {}/env --runtime nvidia --gpus all --ipc=host -p \
             127.0.0.1:8000:8000 some/image:1 --model a/b\n",
            there.model,
            file.display()
        )
    );
}
