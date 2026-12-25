use super::*;

const SECRET: &str = "hf_nobody.may/read*this$1";

/// The files of anyrig itself. The servers of the fake provider lie among them.
fn here(served: &Served) -> Vec<PathBuf> {
    let mut found = holds(&served.computer.home(), SECRET);
    found.retain(|path| !path.starts_with(served.computer.home().join("fake-doors")));
    found
}

/// Every file below this folder in which the text stands.
fn holds(folder: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for one in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, kind) = (one.path(), one.file_type().expect("a kind"));
        if kind.is_dir() {
            found.extend(holds(&path, text));
        } else if kind.is_file() {
            let bytes = fs::read(&path).unwrap_or_default();
            let mut parts = bytes.windows(text.len());
            if parts.any(|part| part == text.as_bytes()) {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn a_secret_lies_on_the_server_and_nowhere_else() {
    let served = Served::new();
    let script = served.script();
    let words = served.words(&["--secret", "HF_TOKEN"], &script);
    let output = served
        .computer
        .command(&words)
        .env("HF_TOKEN", SECRET)
        .output()
        .expect("it starts");
    let answer = is_running(&output);
    assert_eq!(answer["result"]["model"]["secrets"], json!(["HF_TOKEN"]));
    assert!(!text(&output.stdout).contains(SECRET));

    let seen: Vec<_> = processes()
        .into_iter()
        .filter(|line| line.contains(SECRET))
        .collect();
    assert_eq!(seen, [""; 0], "a list of processes shows it");
    assert_eq!(here(&served), Vec::<PathBuf>::new());
    let server = served.computer.cloud().server_folder(&served.server());
    let found = holds(&server.expect("a folder"), SECRET);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].ends_with("env"), "{found:?}");
    let mode = fs::metadata(&found[0]).expect("there").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // The program printed it, and the mark stands in its place.
    served.computer.result(&["models", "end", "chat", "--yes"]);
    let job = served.show()["job"].as_str().expect("a job").to_owned();
    let said = served.computer.run(&["jobs", "output", &job]);
    assert!(
        text(&said.stdout).contains("loading with [secret]"),
        "{said:?}"
    );
    assert_eq!(here(&served), Vec::<PathBuf>::new());
    served.is_over("ended");
}

#[test]
fn a_secret_that_is_not_set_starts_nothing() {
    let served = Served::new();
    let script = served.script();
    for (given, says) in [
        ("ANYRIG_NOT_SET", "is not set on this computer"),
        ("HF_TOKEN=abc", "is no name of a variable"),
    ] {
        let words = served.words(&["--secret", given], &script);
        let (code, answer) = served.computer.json_of(&words);
        assert_eq!(code, i32::from(Cause::Usage.exit_code()), "{answer}");
        let said = answer["error"].to_string();
        assert!(said.contains(says) && !said.contains("abc"), "{said}");
    }
    assert_eq!(served.computer.cloud().starts(), 0);
}
